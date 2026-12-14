//! Frameless, topmost, no-activate transparent floating bar (`WS_EX_LAYERED | WS_EX_NOACTIVATE
//! | WS_EX_TOOLWINDOW | WS_EX_TOPMOST`) matching `FloatingWindow.cs` & macOS visual design.
//!
//! Renders the bundled circular `quota-icon-{light,dark}.png` (or vector `QuotaMoodView` battery
//! mascot in mood mode), dynamic-width period/percentage/reset rows, unread indicator dot,
//! and Ghost-styled hover close button.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::similar_names
)]

use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::mpsc;

use quotabar_model::Point;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    DT_END_ELLIPSIS, DT_LEFT, DT_SINGLELINE, DT_VCENTER, DeleteObject,
};
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA, GetWindowLongPtrW, HWND_TOPMOST,
    IDC_HAND, IDC_SIZEALL, LoadCursorW, RegisterClassExW, SW_HIDE, SW_SHOWNOACTIVATE,
    SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetCursor, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, WM_DPICHANGED, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_RBUTTONUP,
    WM_SETCURSOR, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_POPUP,
};

use crate::assets;
use crate::theme::{UiTheme, vibrant_quota_accent};
use crate::view_model::{AppCommand, FloatingRenderState, RgbColor};
use crate::win32::dib::LayeredSurface;
use crate::win32::platform::{
    contains_cjk, create_ui_font_for_lang, current_hinstance, cursor_pos, dpi_scale_for_window,
    to_wide, window_rect, work_area_for_point,
};
use crate::win32::widgets::{UiRect, draw_mood_mascot};

const FLOATING_CLASS: &str = "QuotaBarFloatingWindow";

/// Events emitted from the floating window `WndProc` back to the controller.
#[derive(Debug, Clone)]
pub enum FloatingUiEvent {
    /// Forward a coordinator command.
    Command(AppCommand),
    /// User right-clicked the floating bar; show context menu.
    RequestContextMenu,
    /// DPI changed; force a fresh layered surface render.
    DpiChanged,
}

struct FloatingWindowState {
    tx: mpsc::Sender<FloatingUiEvent>,
    tracking_leave: bool,
    mouse_down_pos: Option<Point>,
    window_origin: Option<Point>,
    dragging: bool,
    close_rect_px: UiRect,
    close_hovered: bool,
    last_render: Option<FloatingRenderState>,
}

/// Manages the native Win32 layered floating bar window.
pub struct FloatingWindow {
    hwnd: HWND,
    state_ptr: *mut FloatingWindowState,
    visible: bool,
    last_pos: (i32, i32),
    last_state: Option<FloatingRenderState>,
}

impl FloatingWindow {
    /// Registers the window class and creates the hidden layered floating window.
    #[must_use]
    pub fn new(tx: mpsc::Sender<FloatingUiEvent>) -> Self {
        let hinst = current_hinstance();
        let class_name = to_wide(FLOATING_CLASS);

        // SAFETY: `WNDCLASSEXW` is a plain POD struct valid when zeroed.
        let mut wc: WNDCLASSEXW = unsafe { zeroed() };
        wc.cbSize = u32::try_from(size_of::<WNDCLASSEXW>()).unwrap_or(0);
        wc.lpfnWndProc = Some(floating_wnd_proc);
        wc.hInstance = hinst;
        wc.lpszClassName = class_name.as_ptr();
        // SAFETY: Loading standard Win32 hand cursor.
        wc.hCursor = unsafe { LoadCursorW(null_mut(), IDC_HAND) };
        // SAFETY: Registering our unique window class name.
        let _ = unsafe { RegisterClassExW(&raw const wc) };

        let title = to_wide("QuotaBar");
        // SAFETY: Creating a hidden layered topmost tool window with no activation.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                class_name.as_ptr(),
                title.as_ptr(),
                WS_POPUP,
                0,
                0,
                280,
                36,
                null_mut(),
                null_mut(),
                hinst,
                null_mut(),
            )
        };

        let state = Box::new(FloatingWindowState {
            tx,
            tracking_leave: false,
            mouse_down_pos: None,
            window_origin: None,
            dragging: false,
            close_rect_px: UiRect::empty(),
            close_hovered: false,
            last_render: None,
        });
        let state_ptr = Box::into_raw(state);
        if !hwnd.is_null() {
            // SAFETY: Storing `FloatingWindowState` pointer in `GWLP_USERDATA`.
            unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize) };
        }

        Self {
            hwnd,
            state_ptr,
            visible: false,
            last_pos: (0, 0),
            last_state: None,
        }
    }

    /// Underlying `HWND`.
    #[must_use]
    pub const fn hwnd(&self) -> HWND {
        self.hwnd
    }

    /// Whether the floating window is currently visible.
    #[must_use]
    pub const fn is_visible(&self) -> bool {
        self.visible
    }

    /// Forces the next `render` call to repaint even if state is unchanged (e.g. after DPI change).
    pub fn invalidate_cache(&mut self) {
        self.last_state = None;
    }

    /// Renders `state` if dirty, updating the layered BGRA surface and position.
    pub fn render(&mut self, state: &FloatingRenderState) {
        if self.hwnd.is_null() {
            return;
        }
        if !state.visible {
            if self.visible {
                // SAFETY: Hiding our owned layered window.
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
        let close_hovered = if self.state_ptr.is_null() {
            false
        } else {
            // SAFETY: `self.state_ptr` is owned by `self` on the UI thread.
            unsafe { (*self.state_ptr).close_hovered }
        };

        let Some((surface, close_rect)) =
            render_floating_surface_with_layout(state, scale, close_hovered)
        else {
            return;
        };

        if !self.state_ptr.is_null() {
            // SAFETY: `self.state_ptr` is owned by `self` and accessed only on the UI thread.
            let st = unsafe { &mut *self.state_ptr };
            st.close_rect_px = close_rect;
            st.last_render = Some(state.clone());
        }

        let width_px = surface.width();
        let height_px = surface.height();

        let (pos_x, pos_y) = if let (Some(sx), Some(sy)) = (state.saved_x, state.saved_y) {
            let work = work_area_for_point(Point::new(f64::from(sx), f64::from(sy)));
            let clamped = work.clamp(
                f64::from(sx),
                f64::from(sy),
                f64::from(width_px),
                f64::from(height_px),
            );
            (clamped.x.round() as i32, clamped.y.round() as i32)
        } else {
            let work = work_area_for_point(Point::new(f64::from(i32::MAX / 2), 0.0));
            let margin = (24.0 * scale).round();
            let dx = (work.x + work.width - f64::from(width_px) - margin).max(work.x);
            let dy = work.y + margin;
            (dx.round() as i32, dy.round() as i32)
        };
        self.last_pos = (pos_x, pos_y);

        surface.present_to_layered_window(self.hwnd, pos_x, pos_y, state.window_alpha);

        if !self.visible {
            // SAFETY: Showing our owned layered window without stealing focus.
            unsafe { ShowWindow(self.hwnd, SW_SHOWNOACTIVATE) };
            // SAFETY: Ensuring topmost Z-order without activating or resizing.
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
        }
        self.last_state = Some(state.clone());
    }
}

impl Drop for FloatingWindow {
    fn drop(&mut self) {
        if !self.hwnd.is_null() {
            // SAFETY: Clearing `GWLP_USERDATA` before destroying the window.
            unsafe { SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0) };
            // SAFETY: Destroying our owned HWND.
            unsafe { DestroyWindow(self.hwnd) };
            self.hwnd = null_mut();
        }
        if !self.state_ptr.is_null() {
            // SAFETY: Reclaiming the `Box<FloatingWindowState>` allocated in `new`.
            let _ = unsafe { Box::from_raw(self.state_ptr) };
            self.state_ptr = null_mut();
        }
    }
}

/// Renders the floating bar into an off-screen `LayeredSurface` for both live presentation and CI screenshots.
#[must_use]
pub fn render_floating_surface(state: &FloatingRenderState, scale: f64) -> Option<LayeredSurface> {
    render_floating_surface_with_layout(state, scale, false).map(|(surface, _)| surface)
}

#[allow(clippy::too_many_lines)]
fn render_floating_surface_with_layout(
    state: &FloatingRenderState,
    scale: f64,
    close_hovered: bool,
) -> Option<(LayeredSurface, UiRect)> {
    let s = |v: f64| -> i32 { (v * scale).round() as i32 };
    let cjk = state.phase_text.as_deref().is_some_and(contains_cjk)
        || state
            .rows
            .iter()
            .any(|r| contains_cjk(&r.period_label) || contains_cjk(&r.reset_text));
    let font_regular = create_ui_font_for_lang(s(11.5), false, true, cjk);
    let font_bold = create_ui_font_for_lang(s(12.0), true, false, cjk);
    let font_reset = create_ui_font_for_lang(s(11.5), false, false, cjk);

    // Measure text accurately using a tiny scratch surface so width hugs content tightly without clipping.
    let probe = LayeredSurface::new(16, 16)?;
    let (label_w, pct_w, content_w) = if let Some(phase_text) = &state.phase_text {
        let pw = probe.measure_text_width(phase_text, font_regular);
        (s(40.0), s(36.0), pw + s(8.0))
    } else {
        let mut max_label = s(34.0);
        let mut max_pct = s(34.0);
        let mut max_reset = s(24.0);
        for row in &state.rows {
            max_label =
                max_label.max(probe.measure_text_width(&row.period_label, font_regular) + s(7.0));
            max_pct = max_pct.max(probe.measure_text_width(&row.percent_text, font_bold) + s(6.0));
            max_reset =
                max_reset.max(probe.measure_text_width(&row.reset_text, font_reset) + s(4.0));
        }
        (max_label, max_pct, max_label + max_pct + max_reset)
    };

    let icon_size = s(24.0);
    let icon_x = s(8.0);
    let text_left = icon_x + icon_size + s(7.0);
    let close_w = s(20.0);
    let desired_w = (text_left + content_w + close_w + s(10.0)).clamp(s(164.0), s(420.0));
    let height_px = s(f64::from(state.logical_height.max(36)));

    let mut surface = LayeredSurface::new(desired_w, height_px)?;
    let w = surface.width();
    let h = surface.height();
    let theme = UiTheme::for_mode(state.dark);

    let surface_bg = if state.dark {
        RgbColor::new(22, 24, 30)
    } else {
        RgbColor::new(255, 255, 255)
    };
    let text_color = theme.fg;
    let border_color = if state.dark {
        RgbColor::new(72, 78, 92)
    } else {
        RgbColor::new(212, 218, 228)
    };

    // Keep at least alpha=2 so layered hit-testing still receives pointer hover/clicks at 100% transparency.
    let fill_alpha = state.background_alpha.max(2);
    let radius = s(10.0);
    surface.fill_round_rect(0, 0, w, h, radius, surface_bg, fill_alpha);
    if state.background_alpha >= 16 {
        surface.stroke_round_rect(
            0,
            0,
            w,
            h,
            radius,
            border_color,
            state.background_alpha.min(185),
        );
    }

    // Left icon: official circular quota-icon PNG or cute QuotaMoodView battery character.
    let icon_y = (h - icon_size) / 2;
    if state.show_mood_character {
        draw_mood_mascot(
            &mut surface,
            icon_x,
            icon_y,
            icon_size,
            state.mood,
            state.celebrating,
            state.dark,
        );
    } else if let Some(img) = assets::quota_icon(state.dark).or_else(assets::application_logo) {
        surface.blit_rgba(img, icon_x, icon_y, icon_size, icon_size, true, 255);
    } else {
        draw_mood_mascot(
            &mut surface,
            icon_x,
            icon_y,
            icon_size,
            state.mood,
            state.celebrating,
            state.dark,
        );
    }

    if state.has_unread {
        let dot_x = if state.show_mood_character {
            f64::from(icon_x + icon_size + s(1.0))
        } else {
            f64::from(icon_x + icon_size - s(1.5))
        };
        surface.fill_circle(
            dot_x,
            f64::from(icon_y + s(2.5)),
            2.4 * scale,
            RgbColor::new(255, 140, 0),
            255,
        );
    }

    let close_rect = UiRect::new(w - close_w - s(5.0), (h - close_w) / 2, close_w, close_w);
    let text_right = close_rect.x - s(4.0);
    let text_w = (text_right - text_left).max(40);

    if let Some(phase_text) = &state.phase_text {
        surface.draw_text(
            phase_text,
            text_left,
            0,
            text_w,
            h,
            font_regular,
            text_color,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );
    } else {
        let row_count = i32::try_from(state.rows.len().max(1)).unwrap_or(1);
        let pad_v = s(4.0);
        let row_h = (h - pad_v * 2) / row_count;
        for (idx, row) in state.rows.iter().enumerate() {
            let ry = pad_v + i32::try_from(idx).unwrap_or(0) * row_h;
            surface.draw_text(
                &row.period_label,
                text_left,
                ry,
                label_w,
                row_h,
                font_regular,
                text_color,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
            let pct_color = row
                .percent_text
                .trim_end_matches('%')
                .parse::<i32>()
                .ok()
                .map_or(row.accent, |pct| vibrant_quota_accent(pct, state.dark));
            surface.draw_text(
                &row.percent_text,
                text_left + label_w,
                ry,
                pct_w,
                row_h,
                font_bold,
                pct_color,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
            let reset_x = text_left + label_w + pct_w;
            let reset_w = (text_right - reset_x).max(20);
            surface.draw_text(
                &row.reset_text,
                reset_x,
                ry,
                reset_w,
                row_h,
                font_reset,
                text_color,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            );
        }
    }

    if state.show_close_button {
        if close_hovered {
            let hover_bg = if state.dark {
                RgbColor::new(255, 255, 255)
            } else {
                RgbColor::new(15, 23, 42)
            };
            surface.fill_round_rect(
                close_rect.x,
                close_rect.y,
                close_rect.w,
                close_rect.h,
                close_rect.w / 2,
                hover_bg,
                if state.dark { 34 } else { 22 },
            );
        }
        let cx = f64::from(close_rect.x) + f64::from(close_rect.w) * 0.5;
        let cy = f64::from(close_rect.y) + f64::from(close_rect.h) * 0.5;
        let arm = 3.8 * scale;
        let thick = (1.45 * scale).max(1.2);
        let x_col = if close_hovered {
            text_color
        } else {
            theme.muted
        };
        surface.draw_line_aa(cx - arm, cy - arm, cx + arm, cy + arm, thick, x_col, 240);
        surface.draw_line_aa(cx + arm, cy - arm, cx - arm, cy + arm, thick, x_col, 240);
    }

    // SAFETY: Deleting temporary GDI fonts created above.
    unsafe { DeleteObject(font_regular) };
    // SAFETY: Deleting temporary GDI fonts created above.
    unsafe { DeleteObject(font_bold) };
    // SAFETY: Deleting temporary GDI fonts created above.
    unsafe { DeleteObject(font_reset) };

    Some((surface, close_rect))
}

fn repaint_floating_in_place(hwnd: HWND, state: &mut FloatingWindowState) {
    let Some(render) = state.last_render.clone() else {
        return;
    };
    let Some(rect) = window_rect(hwnd) else {
        return;
    };
    let scale = dpi_scale_for_window(hwnd);
    if let Some((surface, close_rect)) =
        render_floating_surface_with_layout(&render, scale, state.close_hovered)
    {
        state.close_rect_px = close_rect;
        surface.present_to_layered_window(
            hwnd,
            rect.x.round() as i32,
            rect.y.round() as i32,
            render.window_alpha,
        );
    }
}

#[allow(clippy::too_many_lines)]
unsafe extern "system" fn floating_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: Reading `GWLP_USERDATA` stored by `FloatingWindow::new`.
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut FloatingWindowState;
    if ptr.is_null() {
        // SAFETY: Forwarding messages prior to state attachment.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    // SAFETY: `ptr` remains valid while `FloatingWindow` is alive on the UI thread.
    let state = unsafe { &mut *ptr };

    match msg {
        WM_MOUSEMOVE => {
            let lx = i32::from((lparam & 0xFFFF) as i16);
            let ly = i32::from(((lparam >> 16) & 0xFFFF) as i16);
            let next_close_hover = state.close_rect_px.contains(lx, ly);
            if next_close_hover != state.close_hovered {
                state.close_hovered = next_close_hover;
                repaint_floating_in_place(hwnd, state);
            }

            if !state.tracking_leave {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: u32::try_from(size_of::<TRACKMOUSEEVENT>()).unwrap_or(0),
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                // SAFETY: `tme` is a valid `TRACKMOUSEEVENT` for `hwnd`.
                let _ = unsafe { TrackMouseEvent(&raw mut tme) };
                state.tracking_leave = true;
                let _ = state
                    .tx
                    .send(FloatingUiEvent::Command(AppCommand::FloatingHover(true)));
            }
            if let (Some(down), Some(origin)) = (state.mouse_down_pos, state.window_origin) {
                let cur = cursor_pos();
                let dx = cur.x - down.x;
                let dy = cur.y - down.y;
                let threshold = 4.0 * dpi_scale_for_window(hwnd);
                if !state.dragging && (dx * dx + dy * dy).sqrt() >= threshold {
                    state.dragging = true;
                    let _ = state
                        .tx
                        .send(FloatingUiEvent::Command(AppCommand::FloatingDragStart));
                }
                if state.dragging
                    && let Some(rect) = window_rect(hwnd)
                {
                    let desired_x = origin.x + dx;
                    let desired_y = origin.y + dy;
                    let work = work_area_for_point(Point::new(desired_x, desired_y));
                    let clamped = work.clamp(desired_x, desired_y, rect.width, rect.height);
                    let (nx, ny) = (clamped.x.round() as i32, clamped.y.round() as i32);
                    // SAFETY: Repositioning layered floating window during drag.
                    unsafe {
                        SetWindowPos(
                            hwnd,
                            null_mut(),
                            nx,
                            ny,
                            0,
                            0,
                            SWP_NOACTIVATE | SWP_NOSIZE | SWP_NOZORDER,
                        )
                    };
                }
            }
            0
        }
        WM_MOUSELEAVE => {
            state.tracking_leave = false;
            if state.close_hovered {
                state.close_hovered = false;
                repaint_floating_in_place(hwnd, state);
            }
            let _ = state
                .tx
                .send(FloatingUiEvent::Command(AppCommand::FloatingHover(false)));
            0
        }
        WM_SETCURSOR => {
            let cursor_id = if state.dragging {
                IDC_SIZEALL
            } else {
                IDC_HAND
            };
            // SAFETY: Loading standard Win32 hand or move cursor.
            let cur = unsafe { LoadCursorW(null_mut(), cursor_id) };
            // SAFETY: Applying cursor for the floating bar.
            unsafe { SetCursor(cur) };
            1
        }
        WM_LBUTTONDOWN => {
            let lx = i32::from((lparam & 0xFFFF) as i16);
            let ly = i32::from(((lparam >> 16) & 0xFFFF) as i16);
            if state.close_rect_px.contains(lx, ly) {
                let _ = state
                    .tx
                    .send(FloatingUiEvent::Command(AppCommand::FloatingClose));
                return 0;
            }
            state.mouse_down_pos = Some(cursor_pos());
            state.window_origin = window_rect(hwnd).map(|r| Point::new(r.x, r.y));
            state.dragging = false;
            // SAFETY: Capturing mouse during potential drag interaction.
            unsafe { SetCapture(hwnd) };
            0
        }
        WM_LBUTTONUP => {
            let was_dragging = state.dragging;
            let had_down = state.mouse_down_pos.is_some();
            state.mouse_down_pos = None;
            state.window_origin = None;
            state.dragging = false;
            // SAFETY: Releasing mouse capture on button up.
            unsafe { ReleaseCapture() };
            if had_down {
                if was_dragging {
                    if let Some(rect) = window_rect(hwnd) {
                        let _ =
                            state
                                .tx
                                .send(FloatingUiEvent::Command(AppCommand::FloatingDragEnd(
                                    Point::new(rect.x, rect.y),
                                )));
                    }
                } else {
                    let _ = state
                        .tx
                        .send(FloatingUiEvent::Command(AppCommand::FloatingPrimaryClick));
                }
            }
            0
        }
        WM_RBUTTONUP => {
            let _ = state.tx.send(FloatingUiEvent::RequestContextMenu);
            0
        }
        WM_DPICHANGED => {
            let _ = state.tx.send(FloatingUiEvent::DpiChanged);
            0
        }
        _ => {
            // SAFETY: Default window procedure for unhandled messages.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}

const _: *const c_void = null();
