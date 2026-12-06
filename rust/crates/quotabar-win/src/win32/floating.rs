//! Frameless, topmost, no-activate transparent floating bar (`WS_EX_LAYERED | WS_EX_NOACTIVATE
//! | WS_EX_TOOLWINDOW | WS_EX_TOPMOST`) with dirty-diff redraws, Per-Monitor DPI scaling,
//! 4px drag threshold + position persistence, hover close button, and click/right-click routing.

use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::mpsc;

use quotabar_model::Point;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_SINGLELINE, DT_VCENTER, DeleteObject,
};
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA, GetWindowLongPtrW, HWND_TOPMOST,
    IDC_HAND, LoadCursorW, RegisterClassExW, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE,
    SWP_NOSIZE, SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos, ShowWindow, WM_DPICHANGED,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_RBUTTONUP, WNDCLASSEXW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::view_model::{AppCommand, FloatingRenderState, RgbColor};
use crate::win32::dib::LayeredSurface;
use crate::win32::platform::{
    create_ui_font, current_hinstance, cursor_pos, dpi_scale_for_window, to_wide, window_rect,
    work_area_for_point,
};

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
    close_rect_px: (i32, i32, i32, i32),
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

        let state = Box::new(FloatingWindowState {
            tx,
            tracking_leave: false,
            mouse_down_pos: None,
            window_origin: None,
            dragging: false,
            close_rect_px: (0, 0, 0, 0),
        });
        let state_ptr = Box::into_raw(state);

        let title = to_wide("QuotaBar");
        // SAFETY: Creating a top-most, no-activate, tool-window layered popup HWND.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                class_name.as_ptr(),
                title.as_ptr(),
                WS_POPUP,
                0,
                0,
                220,
                36,
                null_mut(),
                null_mut(),
                hinst,
                null_mut(),
            )
        };
        if !hwnd.is_null() {
            // SAFETY: Storing our owned `FloatingWindowState` pointer in `GWLP_USERDATA`.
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

    /// Underlying Win32 window handle.
    #[must_use]
    pub const fn hwnd(&self) -> HWND {
        self.hwnd
    }

    /// Whether the floating bar is currently visible.
    #[must_use]
    pub const fn is_visible(&self) -> bool {
        self.visible
    }

    /// Forces a repaint on the next render call (e.g. after `WM_DPICHANGED`).
    pub fn invalidate_cache(&mut self) {
        self.last_state = None;
    }

    /// Renders `state` onto the layered window only when dirty, or hides it when disabled.
    pub fn render(&mut self, state: &FloatingRenderState) {
        if self.hwnd.is_null() {
            return;
        }
        if !state.visible {
            if self.visible {
                // SAFETY: Hiding our owned floating window.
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
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let width_px = (f64::from(state.logical_width) * scale).round() as i32;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let height_px = (f64::from(state.logical_height) * scale).round() as i32;

        let desired_x = state.saved_x.map_or(f64::from(i32::MAX), f64::from);
        let desired_y = state.saved_y.map_or(0.0, f64::from);
        let work = work_area_for_point(Point::new(desired_x, desired_y));
        let target_x = state.saved_x.map_or_else(
            || work.x + work.width - f64::from(width_px) - 24.0 * scale,
            f64::from,
        );
        let target_y = state
            .saved_y
            .map_or_else(|| work.y + 24.0 * scale, f64::from);
        let clamped = work.clamp(
            target_x,
            target_y,
            f64::from(width_px),
            f64::from(height_px),
        );
        #[allow(clippy::cast_possible_truncation)]
        let (pos_x, pos_y) = (clamped.x.round() as i32, clamped.y.round() as i32);
        self.last_pos = (pos_x, pos_y);

        if let Some(mut surface) = LayeredSurface::new(width_px, height_px) {
            let close_rect = paint_floating_surface(&mut surface, state, scale);
            if !self.state_ptr.is_null() {
                // SAFETY: `state_ptr` is uniquely owned by `self` and accessed on the UI thread.
                unsafe { (*self.state_ptr).close_rect_px = close_rect };
            }
            surface.present_to_layered_window(self.hwnd, pos_x, pos_y, state.window_alpha);
        }

        if !self.visible {
            // SAFETY: Showing the layered floating window without stealing focus.
            unsafe { ShowWindow(self.hwnd, SW_SHOWNOACTIVATE) };
            // SAFETY: Ensuring topmost Z-order without activating or moving.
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

#[allow(clippy::too_many_lines)]
fn paint_floating_surface(
    surface: &mut LayeredSurface,
    state: &FloatingRenderState,
    scale: f64,
) -> (i32, i32, i32, i32) {
    let w = surface.width();
    let h = surface.height();
    let s = |v: f64| -> i32 {
        #[allow(clippy::cast_possible_truncation)]
        let px = (v * scale).round() as i32;
        px
    };

    let surface_bg = if state.dark {
        RgbColor::new(22, 24, 30)
    } else {
        RgbColor::new(255, 255, 255)
    };
    let text_color = if state.dark {
        RgbColor::new(244, 246, 252)
    } else {
        RgbColor::new(20, 24, 36)
    };
    let border_color = if state.dark {
        RgbColor::new(72, 78, 92)
    } else {
        RgbColor::new(210, 216, 228)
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
            state.background_alpha.min(180),
        );
    }

    let icon_size = s(24.0);
    let icon_x = s(7.0);
    let icon_y = (h - icon_size) / 2;
    surface.draw_mood_icon(
        icon_x,
        icon_y,
        icon_size,
        state.mood,
        state.show_mood_character,
        state.celebrating,
        state.dark,
    );
    if state.has_unread {
        surface.fill_circle(
            f64::from(icon_x + icon_size - s(2.0)),
            f64::from(icon_y + s(3.0)),
            3.0 * scale,
            RgbColor::new(255, 140, 0),
            255,
        );
    }

    let font_regular = create_ui_font(s(12.0), false, true);
    let font_bold = create_ui_font(s(13.0), true, false);
    let text_left = icon_x + icon_size + s(8.0);
    let close_w = s(22.0);
    let close_rect = (w - close_w - s(4.0), (h - close_w) / 2, close_w, close_w);
    let text_right = close_rect.0 - s(4.0);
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
        let row_h = (h - s(4.0)) / row_count;
        for (idx, row) in state.rows.iter().enumerate() {
            let ry = s(2.0) + i32::try_from(idx).unwrap_or(0) * row_h;
            let label_w = s(44.0);
            let pct_w = s(38.0);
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
            surface.draw_text(
                &row.percent_text,
                text_left + label_w,
                ry,
                pct_w,
                row_h,
                font_bold,
                row.accent,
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
                font_regular,
                text_color,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            );
        }
    }

    if state.show_close_button {
        let close_font = create_ui_font(s(16.0), false, false);
        surface.draw_text(
            "×",
            close_rect.0,
            close_rect.1,
            close_rect.2,
            close_rect.3,
            close_font,
            text_color,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        // SAFETY: Deleting temporary GDI font created above.
        unsafe { DeleteObject(close_font) };
    }

    // SAFETY: Deleting temporary GDI fonts created above.
    unsafe { DeleteObject(font_regular) };
    // SAFETY: Deleting temporary GDI fonts created above.
    unsafe { DeleteObject(font_bold) };

    close_rect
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
                    #[allow(clippy::cast_possible_truncation)]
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
            let _ = state
                .tx
                .send(FloatingUiEvent::Command(AppCommand::FloatingHover(false)));
            0
        }
        WM_LBUTTONDOWN => {
            #[allow(clippy::cast_possible_truncation)]
            let lx = i32::from((lparam & 0xFFFF) as i16);
            #[allow(clippy::cast_possible_truncation)]
            let ly = i32::from(((lparam >> 16) & 0xFFFF) as i16);
            let (cx, cy, cw, ch) = state.close_rect_px;
            if lx >= cx && lx <= cx + cw && ly >= cy && ly <= cy + ch {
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
