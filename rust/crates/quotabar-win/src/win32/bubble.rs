//! Character Notification Bubble (`WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW
//! | WS_EX_TOPMOST`) positioned via `quotabar_model::NotificationBubbleLayout`.

use std::mem::{size_of, zeroed};
use std::ptr::null_mut;
use std::sync::mpsc;

use quotabar_model::{NotificationBubbleLayout, Point, Rect, Size};
use quotabar_policy::QuotaMood;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK, DeleteObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA, GetWindowLongPtrW, HWND_TOPMOST,
    IDC_HAND, LoadCursorW, RegisterClassExW, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE,
    SWP_NOSIZE, SetWindowLongPtrW, SetWindowPos, ShowWindow, WM_LBUTTONDOWN, WNDCLASSEXW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::view_model::{AppCommand, BubbleArtwork, BubbleRenderState, RgbColor};
use crate::win32::dib::LayeredSurface;
use crate::win32::platform::{
    create_ui_font, current_hinstance, dpi_scale_for_window, to_wide, work_area_for_point,
};

const BUBBLE_CLASS: &str = "QuotaBarNotificationBubble";
const DEFAULT_WIDTH: f64 = 420.0;
const MINIMUM_WIDTH: f64 = 340.0;
const CARD_LEFT: f64 = 100.0;
const DEFAULT_HEIGHT: f64 = 152.0;

#[derive(Debug, Clone, Copy)]
struct ButtonHit {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

impl ButtonHit {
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

struct BubbleWindowState {
    tx: mpsc::Sender<AppCommand>,
    id: String,
    token: Option<String>,
    primary_hit: ButtonHit,
    ack_hit: ButtonHit,
}

/// Manages the native Win32 character notification bubble window.
pub struct BubbleWindow {
    hwnd: HWND,
    state_ptr: *mut BubbleWindowState,
    visible: bool,
}

impl BubbleWindow {
    /// Registers the class and creates the hidden notification bubble window.
    #[must_use]
    pub fn new(tx: mpsc::Sender<AppCommand>) -> Self {
        let hinst = current_hinstance();
        let class_name = to_wide(BUBBLE_CLASS);

        // SAFETY: `WNDCLASSEXW` is a plain POD struct valid when zeroed.
        let mut wc: WNDCLASSEXW = unsafe { zeroed() };
        wc.cbSize = u32::try_from(size_of::<WNDCLASSEXW>()).unwrap_or(0);
        wc.lpfnWndProc = Some(bubble_wnd_proc);
        wc.hInstance = hinst;
        wc.lpszClassName = class_name.as_ptr();
        // SAFETY: Loading standard Win32 hand cursor.
        wc.hCursor = unsafe { LoadCursorW(null_mut(), IDC_HAND) };
        // SAFETY: Registering our unique bubble window class.
        let _ = unsafe { RegisterClassExW(&raw const wc) };

        let state = Box::new(BubbleWindowState {
            tx,
            id: String::new(),
            token: None,
            primary_hit: ButtonHit::empty(),
            ack_hit: ButtonHit::empty(),
        });
        let state_ptr = Box::into_raw(state);

        let title = to_wide("QuotaBar");
        // SAFETY: Creating a top-most, no-activate, layered bubble HWND.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                class_name.as_ptr(),
                title.as_ptr(),
                WS_POPUP,
                0,
                0,
                420,
                152,
                null_mut(),
                null_mut(),
                hinst,
                null_mut(),
            )
        };
        if !hwnd.is_null() {
            // SAFETY: Storing `BubbleWindowState` pointer in `GWLP_USERDATA`.
            unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize) };
        }

        Self {
            hwnd,
            state_ptr,
            visible: false,
        }
    }

    /// Underlying window handle.
    #[must_use]
    pub const fn hwnd(&self) -> HWND {
        self.hwnd
    }

    /// Whether the bubble is currently visible.
    #[must_use]
    pub const fn is_visible(&self) -> bool {
        self.visible
    }

    /// Positions and displays `bubble` relative to the floating bar `anchor` rect.
    pub fn show(&mut self, bubble: &BubbleRenderState, anchor: Rect) -> bool {
        if self.hwnd.is_null() {
            return false;
        }
        let scale = dpi_scale_for_window(self.hwnd);
        let work = work_area_for_point(Point::new(anchor.x, anchor.y));
        let max_w = (work.width / scale) - 16.0;
        let logical_w = DEFAULT_WIDTH.min(max_w);
        if logical_w < MINIMUM_WIDTH {
            return false;
        }
        let logical_h = DEFAULT_HEIGHT;
        let anchor_dip = Rect::new(
            anchor.x / scale,
            anchor.y / scale,
            anchor.width / scale,
            anchor.height / scale,
        );
        let work_dip = Rect::new(
            work.x / scale,
            work.y / scale,
            work.width / scale,
            work.height / scale,
        );
        let Some(frame) =
            NotificationBubbleLayout::place(anchor_dip, work_dip, Size::new(logical_w, logical_h))
        else {
            return false;
        };

        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let width_px = (logical_w * scale).round() as i32;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let height_px = (logical_h * scale).round() as i32;
        #[allow(clippy::cast_possible_truncation)]
        let pos_x = (frame.x * scale).round() as i32;
        #[allow(clippy::cast_possible_truncation)]
        let pos_y = (frame.y * scale).round() as i32;

        if let Some(mut surface) = LayeredSurface::new(width_px, height_px) {
            let (primary_hit, ack_hit) = paint_bubble_surface(&mut surface, bubble, scale);
            if !self.state_ptr.is_null() {
                // SAFETY: Updating active bubble ID, token, and button rects on the UI thread.
                let st = unsafe { &mut *self.state_ptr };
                st.id.clone_from(&bubble.id);
                st.token.clone_from(&bubble.delivery_token);
                st.primary_hit = primary_hit;
                st.ack_hit = ack_hit;
            }
            surface.present_to_layered_window(self.hwnd, pos_x, pos_y, 255);
        }

        if !self.visible {
            // SAFETY: Showing the bubble without activating or stealing focus.
            unsafe { ShowWindow(self.hwnd, SW_SHOWNOACTIVATE) };
            // SAFETY: Ensuring topmost Z-order.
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
        true
    }

    /// Hides the notification bubble.
    pub fn hide(&mut self) {
        if self.visible && !self.hwnd.is_null() {
            // SAFETY: Hiding owned notification bubble HWND.
            unsafe { ShowWindow(self.hwnd, SW_HIDE) };
            self.visible = false;
        }
    }
}

impl Drop for BubbleWindow {
    fn drop(&mut self) {
        if !self.hwnd.is_null() {
            // SAFETY: Clearing user data before destroying bubble HWND.
            unsafe { SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0) };
            // SAFETY: Destroying owned bubble HWND.
            unsafe { DestroyWindow(self.hwnd) };
            self.hwnd = null_mut();
        }
        if !self.state_ptr.is_null() {
            // SAFETY: Reclaiming boxed `BubbleWindowState`.
            let _ = unsafe { Box::from_raw(self.state_ptr) };
            self.state_ptr = null_mut();
        }
    }
}

#[allow(clippy::too_many_lines)]
fn paint_bubble_surface(
    surface: &mut LayeredSurface,
    bubble: &BubbleRenderState,
    scale: f64,
) -> (ButtonHit, ButtonHit) {
    let w = surface.width();
    let h = surface.height();
    let s = |v: f64| -> i32 {
        #[allow(clippy::cast_possible_truncation)]
        let px = (v * scale).round() as i32;
        px
    };

    let card_x = s(CARD_LEFT);
    let card_w = (w - card_x).max(160);
    let card_bg = if bubble.dark {
        RgbColor::new(37, 41, 54)
    } else {
        RgbColor::new(254, 254, 255)
    };
    let card_border = if bubble.dark {
        RgbColor::new(66, 73, 88)
    } else {
        RgbColor::new(236, 238, 244)
    };
    let fg = if bubble.dark {
        RgbColor::new(245, 246, 255)
    } else {
        RgbColor::new(16, 24, 47)
    };
    let muted = if bubble.dark {
        RgbColor::new(194, 203, 224)
    } else {
        RgbColor::new(89, 105, 135)
    };

    // Card background & border.
    surface.fill_round_rect(card_x, 0, card_w, h, s(18.0), card_bg, 255);
    surface.stroke_round_rect(card_x, 0, card_w, h, s(18.0), card_border, 255);

    // Character mascot on left.
    let mascot_mood = match bubble.artwork {
        BubbleArtwork::Recovery => QuotaMood::Recovered,
        BubbleArtwork::Bank => QuotaMood::Low,
        BubbleArtwork::Attention => QuotaMood::Exhausted,
        BubbleArtwork::Neutral => QuotaMood::Good,
    };
    surface.draw_mood_icon(
        s(12.0),
        (h - s(76.0)) / 2,
        s(76.0),
        mascot_mood,
        true,
        bubble.artwork == BubbleArtwork::Recovery,
        bubble.dark,
    );

    // Category tag pill.
    let (pill_bg, pill_text) = if bubble.amber_accent {
        if bubble.dark {
            (RgbColor::new(88, 65, 45), RgbColor::new(255, 214, 161))
        } else {
            (RgbColor::new(255, 240, 220), RgbColor::new(147, 96, 45))
        }
    } else if bubble.dark {
        (RgbColor::new(73, 62, 104), RgbColor::new(221, 208, 255))
    } else {
        (RgbColor::new(234, 226, 255), RgbColor::new(103, 81, 165))
    };

    let inner_x = card_x + s(18.0);
    let inner_w = (card_w - s(36.0)).max(120);
    surface.fill_round_rect(inner_x, s(12.0), s(96.0), s(20.0), s(10.0), pill_bg, 255);

    let font_tag = create_ui_font(s(10.0), false, true);
    let font_title = create_ui_font(s(15.0), true, false);
    let font_body = create_ui_font(s(12.0), false, false);
    let font_btn = create_ui_font(s(12.0), false, true);

    surface.draw_text(
        &bubble.category_tag,
        inner_x,
        s(12.0),
        s(96.0),
        s(20.0),
        font_tag,
        pill_text,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );
    surface.draw_text(
        &bubble.title,
        inner_x,
        s(38.0),
        inner_w,
        s(24.0),
        font_title,
        fg,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    );
    surface.draw_text(
        &bubble.body,
        inner_x,
        s(64.0),
        inner_w,
        s(42.0),
        font_body,
        muted,
        DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS,
    );

    // Action buttons row.
    let btn_y = h - s(40.0);
    let btn_h = s(28.0);
    let gap = s(10.0);
    let primary_w = (inner_w - gap) * 55 / 100;
    let ack_w = inner_w - gap - primary_w;
    let primary_hit = ButtonHit {
        x: inner_x,
        y: btn_y,
        w: primary_w,
        h: btn_h,
    };
    let ack_hit = ButtonHit {
        x: inner_x + primary_w + gap,
        y: btn_y,
        w: ack_w,
        h: btn_h,
    };

    let primary_bg = RgbColor::new(0, 103, 192);
    let secondary_bg = if bubble.dark {
        RgbColor::new(56, 62, 78)
    } else {
        RgbColor::new(236, 240, 248)
    };
    surface.fill_round_rect(
        primary_hit.x,
        primary_hit.y,
        primary_hit.w,
        primary_hit.h,
        s(8.0),
        primary_bg,
        255,
    );
    surface.draw_text(
        &bubble.primary_label,
        primary_hit.x,
        primary_hit.y,
        primary_hit.w,
        primary_hit.h,
        font_btn,
        RgbColor::new(255, 255, 255),
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );

    surface.fill_round_rect(
        ack_hit.x,
        ack_hit.y,
        ack_hit.w,
        ack_hit.h,
        s(8.0),
        secondary_bg,
        255,
    );
    surface.draw_text(
        &bubble.acknowledge_label,
        ack_hit.x,
        ack_hit.y,
        ack_hit.w,
        ack_hit.h,
        font_btn,
        fg,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );

    // SAFETY: Deleting temporary GDI tag font.
    unsafe { DeleteObject(font_tag) };
    // SAFETY: Deleting temporary GDI title font.
    unsafe { DeleteObject(font_title) };
    // SAFETY: Deleting temporary GDI body font.
    unsafe { DeleteObject(font_body) };
    // SAFETY: Deleting temporary GDI button font.
    unsafe { DeleteObject(font_btn) };

    (primary_hit, ack_hit)
}

unsafe extern "system" fn bubble_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: Reading `GWLP_USERDATA` stored by `BubbleWindow::new`.
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut BubbleWindowState;
    if ptr.is_null() {
        // SAFETY: Default window procedure prior to state attachment.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    // SAFETY: `ptr` is valid while `BubbleWindow` is alive on the UI thread.
    let state = unsafe { &mut *ptr };

    if msg == WM_LBUTTONDOWN {
        #[allow(clippy::cast_possible_truncation)]
        let px = i32::from((lparam & 0xFFFF) as i16);
        #[allow(clippy::cast_possible_truncation)]
        let py = i32::from(((lparam >> 16) & 0xFFFF) as i16);
        if state.primary_hit.contains(px, py) {
            let _ = state.tx.send(AppCommand::BubbleAction {
                id: state.id.clone(),
                token: state.token.clone(),
            });
            return 0;
        }
        if state.ack_hit.contains(px, py) {
            let _ = state.tx.send(AppCommand::BubbleAcknowledge {
                id: state.id.clone(),
                token: state.token.clone(),
            });
            return 0;
        }
    }
    // SAFETY: Default window procedure for unhandled messages.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}
