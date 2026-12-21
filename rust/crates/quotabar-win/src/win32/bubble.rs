//! Character Notification Bubble popup window (`WS_EX_LAYERED | WS_EX_NOACTIVATE
//! | WS_EX_TOOLWINDOW | WS_EX_TOPMOST`) matching `CharacterNotificationBubble.cs` & macOS `AppKit`.
//!
//! Renders the real cropped `NotificationCharacters/{attention,bank,neutral,recovery}.png` mascot
//! on the left, a soft-shadowed rounded speech card with left-pointing pointer tail, category pill,
//! title/body, and Tactile Primary & Secondary buttons.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::similar_names,
    clippy::too_many_lines
)]

use std::mem::{size_of, zeroed};
use std::ptr::null_mut;
use std::sync::mpsc;

use quotabar_model::{NotificationBubbleLayout, Point, Rect, Size};
use quotabar_policy::QuotaMood;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK, DeleteObject,
};
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    TME_CANCEL, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GWLP_USERDATA, GetWindowLongPtrW, HWND_TOPMOST,
    IDC_ARROW, IDC_HAND, LoadCursorW, RegisterClassExW, SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE,
    SWP_NOSIZE, SetCursor, SetWindowLongPtrW, SetWindowPos, ShowWindow, WM_LBUTTONDOWN,
    WM_MOUSEMOVE, WM_SETCURSOR, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
};

use crate::assets;
use crate::theme::{TactileButtonState, TactileButtonVariant};
use crate::view_model::{AppCommand, BubbleArtwork, BubbleRenderState, RgbColor, clamped_span};
use crate::win32::dib::LayeredSurface;
use crate::win32::platform::{
    contains_cjk, create_ui_font_for_lang, current_hinstance, dpi_scale_for_window, to_wide,
    work_area_for_point,
};
use crate::win32::widgets::{UiRect, draw_mood_mascot, draw_tactile_button};

const BUBBLE_CLASS: &str = "QuotaBarNotificationBubbleWindow";
const DEFAULT_WIDTH: f64 = 432.0;
const MIN_WIDTH: f64 = 340.0;
const CARD_LEFT: f64 = 112.0;
const CONTENT_HEIGHT: f64 = 176.0;

struct BubbleWindowState {
    tx: mpsc::Sender<AppCommand>,
    id: String,
    token: Option<String>,
    primary_hit: UiRect,
    ack_hit: UiRect,
    hovered_primary: bool,
    hovered_ack: bool,
    tracking_leave: bool,
    render: Option<BubbleRenderState>,
    frame: Rect,
    scale: f64,
}

/// Manages the layered character notification bubble popup.
pub struct BubbleWindow {
    hwnd: HWND,
    state_ptr: *mut BubbleWindowState,
    visible: bool,
}

impl BubbleWindow {
    /// Creates the hidden character notification bubble window.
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
        // SAFETY: Loading standard Win32 arrow cursor.
        wc.hCursor = unsafe { LoadCursorW(null_mut(), IDC_ARROW) };
        // SAFETY: Registering our unique notification bubble class.
        let _ = unsafe { RegisterClassExW(&raw const wc) };

        let title = to_wide("QuotaBar");
        // SAFETY: Creating a hidden topmost layered popup without activation.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                class_name.as_ptr(),
                title.as_ptr(),
                WS_POPUP,
                0,
                0,
                432,
                154,
                null_mut(),
                null_mut(),
                hinst,
                null_mut(),
            )
        };

        let state = Box::new(BubbleWindowState {
            tx,
            id: String::new(),
            token: None,
            primary_hit: UiRect::empty(),
            ack_hit: UiRect::empty(),
            hovered_primary: false,
            hovered_ack: false,
            tracking_leave: false,
            render: None,
            frame: Rect::new(0.0, 0.0, 0.0, 0.0),
            scale: 1.0,
        });
        let state_ptr = Box::into_raw(state);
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

    /// Underlying `HWND`.
    #[must_use]
    pub const fn hwnd(&self) -> HWND {
        self.hwnd
    }

    /// Whether the notification bubble is currently visible.
    #[must_use]
    pub const fn is_visible(&self) -> bool {
        self.visible
    }

    /// Shows `bubble` positioned cleanly beside `anchor` via `NotificationBubbleLayout::place`.
    pub fn show(&mut self, bubble: &BubbleRenderState, anchor: Rect) -> bool {
        if self.hwnd.is_null() {
            return false;
        }
        let scale = dpi_scale_for_window(self.hwnd);
        let work_px = work_area_for_point(Point::new(anchor.x, anchor.y));
        let logical_work = Rect::new(
            work_px.x / scale,
            work_px.y / scale,
            work_px.width / scale,
            work_px.height / scale,
        );
        let logical_anchor = Rect::new(
            anchor.x / scale,
            anchor.y / scale,
            anchor.width / scale,
            anchor.height / scale,
        );
        let width_dip = DEFAULT_WIDTH.min(logical_work.width - 16.0);
        if width_dip < MIN_WIDTH {
            return false;
        }
        let height_dip = CONTENT_HEIGHT;
        let Some(frame_dip) = NotificationBubbleLayout::place(
            logical_anchor,
            logical_work,
            Size::new(width_dip, height_dip),
        ) else {
            return false;
        };

        let Some((surface, primary_hit, ack_hit)) =
            render_bubble_surface_with_layout(bubble, width_dip, height_dip, scale, false, false)
        else {
            return false;
        };

        if !self.state_ptr.is_null() {
            // SAFETY: `self.state_ptr` is owned by `self` on the UI thread.
            unsafe {
                let st = &mut *self.state_ptr;
                st.id.clone_from(&bubble.id);
                st.token.clone_from(&bubble.delivery_token);
                st.primary_hit = primary_hit;
                st.ack_hit = ack_hit;
                st.render = Some(bubble.clone());
                st.frame = frame_dip;
                st.scale = scale;
            }
        }

        let pos_x = (frame_dip.x * scale).round() as i32;
        let pos_y = (frame_dip.y * scale).round() as i32;
        surface.present_to_layered_window(self.hwnd, pos_x, pos_y, 255);

        if !self.visible {
            // SAFETY: Showing bubble popup without activating it.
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
            // SAFETY: The window owns this state on the UI thread.
            let state = unsafe { &mut *self.state_ptr };
            if state.tracking_leave {
                track_leave(self.hwnd, TME_CANCEL | TME_LEAVE);
                let _ = state.tx.send(AppCommand::BubbleInteractionChanged(false));
            }
            state.tracking_leave = false;
            state.hovered_primary = false;
            state.hovered_ack = false;
            state.render = None;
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

/// Renders the Character Notification Bubble to an off-screen `LayeredSurface` for CI screenshot verification.
#[must_use]
pub fn render_bubble_surface(bubble: &BubbleRenderState, scale: f64) -> Option<LayeredSurface> {
    render_bubble_surface_with_layout(bubble, DEFAULT_WIDTH, CONTENT_HEIGHT, scale, false, false)
        .map(|(surface, _, _)| surface)
}

fn render_bubble_surface_with_layout(
    bubble: &BubbleRenderState,
    width_dip: f64,
    height_dip: f64,
    scale: f64,
    hover_primary: bool,
    hover_ack: bool,
) -> Option<(LayeredSurface, UiRect, UiRect)> {
    let width_px = (width_dip * scale).round() as i32;
    let height_px = (height_dip * scale).round() as i32;
    let mut surface = LayeredSurface::new(width_px, height_px)?;
    let (p_hit, a_hit) =
        paint_bubble_surface(&mut surface, bubble, scale, hover_primary, hover_ack);
    Some((surface, p_hit, a_hit))
}

fn paint_bubble_surface(
    surface: &mut LayeredSurface,
    bubble: &BubbleRenderState,
    scale: f64,
    hover_primary: bool,
    hover_ack: bool,
) -> (UiRect, UiRect) {
    let w = surface.width();
    let h = surface.height();
    let s = |v: f64| -> i32 { (v * scale).round() as i32 };

    let shadow_pad = s(6.0);
    let card_x = s(CARD_LEFT);
    let card_y = shadow_pad;
    let card_w = (w - card_x - shadow_pad).max(160);
    let card_h = (h - shadow_pad * 2).max(120);
    let card_r = s(20.0);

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

    // Soft diffused drop shadow behind speech card.
    surface.draw_round_rect_shadow(card_x, card_y, card_w, card_h, card_r, s(3.0), s(6.0), 28);

    // Speech bubble card + left-pointing speech tail triangle.
    surface.fill_round_rect(card_x, card_y, card_w, card_h, card_r, card_bg, 255);
    surface.stroke_round_rect(card_x, card_y, card_w, card_h, card_r, card_border, 255);

    let tail_y = f64::from(card_y) + f64::from(card_h) * 0.54;
    surface.fill_triangle(
        (f64::from(card_x) + 1.5, tail_y - 10.0 * scale),
        (f64::from(card_x) - 12.0 * scale, tail_y),
        (f64::from(card_x) + 1.5, tail_y + 10.0 * scale),
        card_bg,
        255,
    );

    // Real bundled NotificationCharacters PNG artwork on the left (cropped to match WPF).
    // The PNG artwork already includes its own baked soft contact shadow.
    let mascot_w = s(106.0);
    let mascot_h = s(122.0);
    let mascot_y = (h - mascot_h - s(6.0)).max(0);
    if let Some(art_img) = assets::character_artwork(bubble.artwork) {
        surface.blit_rgba_contain(art_img, s(2.0), mascot_y, mascot_w, mascot_h, 255);
    } else {
        let mascot_mood = match bubble.artwork {
            BubbleArtwork::Recovery => QuotaMood::Recovered,
            BubbleArtwork::Bank => QuotaMood::Low,
            BubbleArtwork::Attention => QuotaMood::Exhausted,
            BubbleArtwork::Neutral => QuotaMood::Good,
        };
        draw_mood_mascot(
            surface,
            s(12.0),
            mascot_y + s(14.0),
            s(84.0),
            mascot_mood,
            bubble.artwork == BubbleArtwork::Recovery,
            bubble.dark,
        );
    }

    // Category tag pill (auto-sized to localized text width).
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

    let cjk = contains_cjk(&bubble.title)
        || contains_cjk(&bubble.body)
        || contains_cjk(&bubble.category_tag);
    let font_tag = create_ui_font_for_lang(s(11.0), false, true, cjk);
    let font_title = create_ui_font_for_lang(s(17.0), false, true, cjk);
    let font_body = create_ui_font_for_lang(s(13.0), false, false, cjk);
    let font_btn = create_ui_font_for_lang(s(12.5), false, true, cjk);

    let inner_x = card_x + s(20.0);
    let inner_w = (card_w - s(40.0)).max(120);
    let pill_w = clamped_span(
        surface.measure_text_width(&bubble.category_tag, font_tag) + s(24.0),
        s(66.0),
        inner_w,
    );
    let pill_h = s(22.0);
    let pill_y = card_y + s(14.0);
    surface.fill_round_rect(inner_x, pill_y, pill_w, pill_h, pill_h / 2, pill_bg, 255);
    surface.draw_text(
        &bubble.category_tag,
        inner_x,
        pill_y,
        pill_w,
        pill_h,
        font_tag,
        pill_text,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );

    surface.draw_text(
        &bubble.title,
        inner_x,
        card_y + s(42.0),
        inner_w,
        s(24.0),
        font_title,
        fg,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    );
    surface.draw_text(
        &bubble.body,
        inner_x,
        card_y + s(70.0),
        inner_w,
        s(42.0),
        font_body,
        muted,
        DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS,
    );

    // Action buttons row: Tactile Primary (1.2fr) + Tactile Secondary (1.0fr).
    let btn_h = s(32.0);
    let btn_y = card_y + card_h - btn_h - s(14.0);
    let gap = s(12.0);
    let primary_w = ((inner_w - gap) * 12) / 22;
    let ack_w = inner_w - gap - primary_w;
    let primary_hit = UiRect::new(inner_x, btn_y, primary_w, btn_h);
    let ack_hit = UiRect::new(inner_x + primary_w + gap, btn_y, ack_w, btn_h);

    draw_tactile_button(
        surface,
        primary_hit,
        &bubble.primary_label,
        font_btn,
        TactileButtonVariant::Primary,
        if hover_primary {
            TactileButtonState::Hover
        } else {
            TactileButtonState::Normal
        },
        bubble.dark,
        scale,
    );
    draw_tactile_button(
        surface,
        ack_hit,
        &bubble.acknowledge_label,
        font_btn,
        TactileButtonVariant::Secondary,
        if hover_ack {
            TactileButtonState::Hover
        } else {
            TactileButtonState::Normal
        },
        bubble.dark,
        scale,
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

    match msg {
        WM_MOUSEMOVE => {
            let px = i32::from((lparam & 0xFFFF) as i16);
            let py = i32::from(((lparam >> 16) & 0xFFFF) as i16);
            if !state.tracking_leave && track_leave(hwnd, TME_LEAVE) {
                state.tracking_leave = true;
                let _ = state.tx.send(AppCommand::BubbleInteractionChanged(true));
            }
            let primary = state.primary_hit.contains(px, py);
            let ack = state.ack_hit.contains(px, py);
            if (primary, ack) != (state.hovered_primary, state.hovered_ack) {
                state.hovered_primary = primary;
                state.hovered_ack = ack;
                redraw_hover(hwnd, state);
            }
            0
        }
        WM_MOUSELEAVE => {
            if state.tracking_leave {
                state.tracking_leave = false;
                state.hovered_primary = false;
                state.hovered_ack = false;
                let _ = state.tx.send(AppCommand::BubbleInteractionChanged(false));
                redraw_hover(hwnd, state);
            }
            0
        }
        WM_LBUTTONDOWN => {
            let px = i32::from((lparam & 0xFFFF) as i16);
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
            0
        }
        WM_SETCURSOR => {
            let cursor_id = if state.hovered_primary || state.hovered_ack {
                IDC_HAND
            } else {
                IDC_ARROW
            };
            // SAFETY: Loading standard Win32 hand or arrow cursor.
            let cur = unsafe { LoadCursorW(null_mut(), cursor_id) };
            // SAFETY: Applying interactive cursor for the bubble buttons.
            unsafe { SetCursor(cur) };
            1
        }
        _ => {
            // SAFETY: Default window procedure for unhandled messages.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}

fn track_leave(hwnd: HWND, flags: u32) -> bool {
    let mut event = TRACKMOUSEEVENT {
        cbSize: u32::try_from(size_of::<TRACKMOUSEEVENT>()).unwrap_or(0),
        dwFlags: flags,
        hwndTrack: hwnd,
        dwHoverTime: 0,
    };
    // SAFETY: The structure describes the owned bubble window.
    unsafe { TrackMouseEvent(&raw mut event) != 0 }
}

fn redraw_hover(hwnd: HWND, state: &BubbleWindowState) {
    let Some(bubble) = &state.render else {
        return;
    };
    if let Some((surface, _, _)) = render_bubble_surface_with_layout(
        bubble,
        state.frame.width,
        state.frame.height,
        state.scale,
        state.hovered_primary,
        state.hovered_ack,
    ) {
        surface.present_to_layered_window(
            hwnd,
            (state.frame.x * state.scale).round() as i32,
            (state.frame.y * state.scale).round() as i32,
            255,
        );
    }
}
