//! Custom-painted double-buffered Win32 5-page Settings window matching `SettingsWindow.cs`,
//! `SettingsVisual.cs`, `TactileButtonVisuals.cs`, `AccountQuotaOverview.cs`,
//! `NotificationMatrixSettingsView.cs`, `DynamicThresholdChipsView.cs`, `BarkSettingsView.cs`,
//! `SettingsGuideIllustration.cs`, and macOS `AppKit`.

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

use quotabar_model::{CodexDisplayLanguage, Point, QuotaLocalization, product_links};
use quotabar_policy::{
    NotificationCategory, NotificationChannel, NotificationPolicyPreferences, QuotaMood,
};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, ClientToScreen, CreateSolidBrush, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_RIGHT,
    DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK, DeleteObject, EndPaint, HBRUSH, HDC, HFONT,
    InvalidateRect, PAINTSTRUCT, SetBkColor, SetTextColor,
};
use windows_sys::Win32::UI::Controls::{EM_SETPASSWORDCHAR, WM_MOUSELEAVE};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, SetFocus, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    ES_AUTOHSCROLL, ES_PASSWORD, ES_READONLY, GWLP_USERDATA, GetClientRect, GetWindowLongPtrW,
    GetWindowTextLengthW, GetWindowTextW, IDC_ARROW, IDC_HAND, IDYES, LoadCursorW, MB_DEFBUTTON2,
    MB_ICONWARNING, MB_YESNO, MF_CHECKED, MF_STRING, MF_UNCHECKED, MessageBoxW, MoveWindow,
    RegisterClassExW, SW_HIDE, SW_SHOW, SendMessageW, SetCursor, SetForegroundWindow,
    SetWindowLongPtrW, SetWindowTextW, ShowWindow, TPM_LEFTALIGN, TPM_RETURNCMD, TPM_TOPALIGN,
    TrackPopupMenuEx, WM_CLOSE, WM_COMMAND, WM_CTLCOLOREDIT, WM_ERASEBKGND, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_SETCURSOR, WM_SETFONT, WM_SIZE,
    WNDCLASSEXW, WS_CHILD, WS_OVERLAPPEDWINDOW, WS_TABSTOP, WS_VISIBLE,
};

use crate::assets;
use crate::theme::{TactileButtonState, TactileButtonVariant, UiTheme, readable_quota_accent};
use crate::updates::UpdateOperationPhase;
use crate::view_model::{
    AppCommand, RgbColor, SettingsPage, SettingsRenderState, clamped_span, scaled_top_level_bounds,
};
use crate::win32::dib::LayeredSurface;
use crate::win32::platform::{
    apply_dark_titlebar, create_ui_font, create_ui_font_for_lang, current_hinstance,
    dpi_scale_for_window, from_wide_slice, load_app_icon, to_wide, work_area_for_point,
};
use crate::win32::widgets::{
    UiRect, draw_account_circle_icon, draw_bark_bell_icon, draw_bark_phone_illustration, draw_card,
    draw_checkbox, draw_chevron_down, draw_disclosure_chevron, draw_eye_icon, draw_mood_mascot,
    draw_nav_icon, draw_shield_icon, draw_slim_scrollbar, draw_tactile_button, draw_toggle_switch,
};

const SETTINGS_CLASS: &str = "QuotaBarSettingsWindow";
const BARK_APP_STORE_URL: &str =
    "https://apps.apple.com/app/bark-custom-notifications/id1403753865";
const BARK_TUTORIAL_URL: &str = "https://bark.day.app/#/tutorial";

const ID_BARK_EDIT: isize = 3401;
const ID_THRESHOLD_EDIT: isize = 3402;
const EN_CHANGE: u32 = 0x0300;
const EN_KILLFOCUS: u32 = 0x0200;

const MATRIX_CATEGORIES: [NotificationCategory; 5] = [
    NotificationCategory::QuotaExhausted,
    NotificationCategory::QuotaRecovered,
    NotificationCategory::QuotaLow,
    NotificationCategory::BankExpiring72h,
    NotificationCategory::UpdateAvailable,
];

const ALL_CHANNELS: [NotificationChannel; 3] = [
    NotificationChannel::Bubble,
    NotificationChannel::System,
    NotificationChannel::Mobile,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SettingsHit {
    None,
    Nav(usize),
    // Page 1: Account
    AccLogin,
    AccCancel,
    AccRefresh,
    AccDetails,
    AccLogout,
    AccTroubleshootToggle,
    AccReload,
    // Page 2: Display
    DispThemeDropdown,
    DispLangDropdown,
    DispFloatingToggle,
    DispTransparencySlider,
    DispTrayQuotaToggle,
    DispStartupToggle,
    // Page 3: Reminders
    RemMaster(usize),
    RemColAll(usize),
    RemCell(usize, usize),
    RemRemoveLow(i32),
    RemAddLow,
    RemRemoveBank(i32),
    RemAddBank,
    RemTest,
    RemPause,
    RemPreviewBubble,
    RemOpenMessages,
    RemEnableFloating,
    RemRetryPolicy,
    RemMoodsToggle,
    RemCelebrationToggle,
    RemPreviewCelebration,
    RemSystemNotif,
    // Page 4: Mobile (Bark)
    BarkToggle,
    BarkReveal,
    BarkSave,
    BarkClear,
    BarkTest,
    BarkGetApp,
    BarkGuideTest,
    BarkTutorial,
    // Page 5: About
    UpdAutoToggle,
    UpdRemindersToggle,
    UpdCheck,
    UpdInstall,
    UpdNotes,
    UpdSnooze,
    UpdSkip,
    UpdCancel,
    UpdBetaToggle,
    LinkGitHub,
    LinkFeedback,
    LinkWebsite,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InlineAddKind {
    Low,
    Bank,
}

struct HitItem {
    rect: UiRect,
    hit: SettingsHit,
    enabled: bool,
}

struct SettingsLayout {
    hits: Vec<HitItem>,
    slider_track: UiRect,
    bark_input_rect: Option<UiRect>,
    inline_add_rect: Option<UiRect>,
    content_height: i32,
    viewport_height: i32,
    max_scroll: i32,
    sidebar_w: i32,
}

impl SettingsLayout {
    fn empty() -> Self {
        Self {
            hits: Vec::new(),
            slider_track: UiRect::empty(),
            bark_input_rect: None,
            inline_add_rect: None,
            content_height: 0,
            viewport_height: 0,
            max_scroll: 0,
            sidebar_w: 202,
        }
    }

    fn push(&mut self, rect: UiRect, hit: SettingsHit, enabled: bool) {
        self.hits.push(HitItem { rect, hit, enabled });
    }

    fn hit_test(&self, x: i32, y: i32) -> SettingsHit {
        for item in self.hits.iter().rev() {
            if item.enabled && item.rect.contains(x, y) {
                return item.hit;
            }
        }
        SettingsHit::None
    }
}

#[allow(clippy::struct_excessive_bools)]
struct SettingsWindowState {
    tx: mpsc::Sender<AppCommand>,
    reveal_key_callback: Box<dyn Fn() -> Option<String>>,
    vm: Option<SettingsRenderState>,
    policy: NotificationPolicyPreferences,
    scroll_y: i32,
    hovered: SettingsHit,
    pressed: SettingsHit,
    tracking_leave: bool,
    dragging_slider: bool,
    troubleshoot_expanded: bool,
    bark_draft: String,
    bark_revealed: bool,
    bark_saved_reveal: bool,
    inline_add: Option<InlineAddKind>,
    hwnd_bark_edit: HWND,
    hwnd_threshold_edit: HWND,
    edit_font: HFONT,
    edit_bg_brush: HBRUSH,
    edit_bg_color: RgbColor,
    edit_fg_color: RgbColor,
    syncing_edit: bool,
    layout: SettingsLayout,
}

/// Manages the custom-painted native Win32 5-page Settings window.
pub struct SettingsWindow {
    hwnd: HWND,
    state_ptr: *mut SettingsWindowState,
    visible: bool,
}

impl SettingsWindow {
    /// Creates the hidden 5-page Settings window.
    #[must_use]
    pub fn new(
        tx: mpsc::Sender<AppCommand>,
        reveal_key_callback: Box<dyn Fn() -> Option<String>>,
    ) -> Self {
        let hinst = current_hinstance();
        let class_name = to_wide(SETTINGS_CLASS);

        // SAFETY: `WNDCLASSEXW` is a plain POD struct valid when zeroed.
        let mut wc: WNDCLASSEXW = unsafe { zeroed() };
        wc.cbSize = u32::try_from(size_of::<WNDCLASSEXW>()).unwrap_or(0);
        wc.lpfnWndProc = Some(settings_wnd_proc);
        wc.hInstance = hinst;
        wc.hIcon = load_app_icon(32);
        wc.hIconSm = load_app_icon(16);
        wc.lpszClassName = class_name.as_ptr();
        // SAFETY: Loading standard arrow cursor.
        wc.hCursor = unsafe { LoadCursorW(null_mut(), IDC_ARROW) };
        // SAFETY: Registering our unique settings window class.
        let _ = unsafe { RegisterClassExW(&raw const wc) };

        let title = to_wide("QuotaBar — Settings");
        // SAFETY: Creating the resizable 5-page Settings top-level window matching WPF 1100×800.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class_name.as_ptr(),
                title.as_ptr(),
                WS_OVERLAPPEDWINDOW,
                120,
                60,
                1100,
                780,
                null_mut(),
                null_mut(),
                hinst,
                null_mut(),
            )
        };

        let scale = dpi_scale_for_window(hwnd);
        if !hwnd.is_null() {
            let (x, y, w, h) =
                scaled_top_level_bounds(work_area_for_point(Point::ZERO), 1100.0, 780.0, scale);
            // SAFETY: Sizing the newly created Settings window for monitor DPI.
            let _ = unsafe { MoveWindow(hwnd, x, y, w, h, 0) };
        }

        let edit_font = create_ui_font((15.0 * scale).round() as i32, false, false);
        let edit_bg_color = RgbColor::new(255, 255, 255);
        // SAFETY: Creating background brush for borderless child EDIT controls.
        let edit_bg_brush = unsafe { CreateSolidBrush(edit_bg_color.to_colorref()) };

        let edit_class = to_wide("EDIT");
        let empty = to_wide("");
        // SAFETY: Creating hidden password EDIT overlay for Bark Device Key input.
        let hwnd_bark_edit = unsafe {
            CreateWindowExW(
                0,
                edit_class.as_ptr(),
                empty.as_ptr(),
                WS_CHILD | WS_TABSTOP | (ES_AUTOHSCROLL as u32) | (ES_PASSWORD as u32),
                0,
                0,
                10,
                10,
                hwnd,
                ID_BARK_EDIT as _,
                hinst,
                null_mut(),
            )
        };
        if !hwnd_bark_edit.is_null() {
            // SAFETY: Setting UI font on Bark EDIT control.
            unsafe { SendMessageW(hwnd_bark_edit, WM_SETFONT, edit_font as WPARAM, 1) };
        }

        // SAFETY: Creating hidden inline numeric EDIT overlay for adding dynamic thresholds.
        let hwnd_threshold_edit = unsafe {
            CreateWindowExW(
                0,
                edit_class.as_ptr(),
                empty.as_ptr(),
                WS_CHILD | WS_TABSTOP | (ES_AUTOHSCROLL as u32),
                0,
                0,
                10,
                10,
                hwnd,
                ID_THRESHOLD_EDIT as _,
                hinst,
                null_mut(),
            )
        };
        if !hwnd_threshold_edit.is_null() {
            // SAFETY: Setting UI font on threshold EDIT control.
            unsafe { SendMessageW(hwnd_threshold_edit, WM_SETFONT, edit_font as WPARAM, 1) };
        }

        let state = Box::new(SettingsWindowState {
            tx,
            reveal_key_callback,
            vm: None,
            policy: NotificationPolicyPreferences::default(),
            scroll_y: 0,
            hovered: SettingsHit::None,
            pressed: SettingsHit::None,
            tracking_leave: false,
            dragging_slider: false,
            troubleshoot_expanded: false,
            bark_draft: String::new(),
            bark_revealed: false,
            bark_saved_reveal: false,
            inline_add: None,
            hwnd_bark_edit,
            hwnd_threshold_edit,
            edit_font,
            edit_bg_brush,
            edit_bg_color,
            edit_fg_color: RgbColor::new(32, 32, 34),
            syncing_edit: false,
            layout: SettingsLayout::empty(),
        });
        let state_ptr = Box::into_raw(state);
        if !hwnd.is_null() {
            // SAFETY: Storing `SettingsWindowState` pointer in `GWLP_USERDATA`.
            unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, state_ptr as isize) };
        }

        Self {
            hwnd,
            state_ptr,
            visible: false,
        }
    }

    /// Shows and focuses the Settings window.
    pub fn show(&mut self) {
        if self.hwnd.is_null() {
            return;
        }
        // SAFETY: Showing our owned Settings window.
        unsafe { ShowWindow(self.hwnd, SW_SHOW) };
        // SAFETY: Bringing Settings window to foreground on user request.
        let _ = unsafe { SetForegroundWindow(self.hwnd) };
        // SAFETY: Invalidating client area to paint cleanly.
        unsafe { InvalidateRect(self.hwnd, null(), 0) };
        self.visible = true;
    }

    /// Whether the Settings window is currently visible.
    #[must_use]
    pub const fn is_visible(&self) -> bool {
        self.visible
    }

    /// Synchronizes view model & policy and triggers a double-buffered repaint.
    pub fn render(&mut self, vm: &SettingsRenderState, policy: &NotificationPolicyPreferences) {
        if self.hwnd.is_null() || self.state_ptr.is_null() {
            return;
        }
        apply_dark_titlebar(self.hwnd, vm.dark);
        let wide_title = to_wide(&vm.window_title);
        // SAFETY: Updating top-level window caption.
        unsafe { SetWindowTextW(self.hwnd, wide_title.as_ptr()) };

        // SAFETY: `state_ptr` is owned by `self` and accessed only on the UI thread.
        let st = unsafe { &mut *self.state_ptr };
        let page_changed = st
            .vm
            .as_ref()
            .is_some_and(|prev| prev.selected_page != vm.selected_page);
        if page_changed {
            st.scroll_y = 0;
            st.inline_add = None;
            hide_bark_secret(st);
        }
        st.vm = Some(vm.clone());
        st.policy = policy.clone();

        let theme = UiTheme::for_mode(vm.dark);
        if st.edit_bg_color != theme.input_bg {
            st.edit_bg_color = theme.input_bg;
            st.edit_fg_color = theme.fg;
            if !st.edit_bg_brush.is_null() {
                // SAFETY: Deleting previous child EDIT brush.
                unsafe { DeleteObject(st.edit_bg_brush) };
            }
            // SAFETY: Creating themed solid brush for child EDIT controls.
            st.edit_bg_brush = unsafe { CreateSolidBrush(theme.input_bg.to_colorref()) };
        }

        // SAFETY: Triggering repaint of the double-buffered settings surface.
        unsafe { InvalidateRect(self.hwnd, null(), 0) };
    }

    /// Hides the Settings window without destroying it.
    pub fn hide(&mut self) {
        if !self.hwnd.is_null() {
            if !self.state_ptr.is_null() {
                // SAFETY: Clearing any revealed secret when window hides.
                let st = unsafe { &mut *self.state_ptr };
                hide_bark_secret(st);
            }
            // SAFETY: Hiding owned Settings window.
            unsafe { ShowWindow(self.hwnd, SW_HIDE) };
            self.visible = false;
        }
    }
}

impl Drop for SettingsWindow {
    fn drop(&mut self) {
        if !self.hwnd.is_null() {
            // SAFETY: Clearing user data prior to destroying window.
            unsafe { SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0) };
            // SAFETY: Destroying owned window (and child EDIT controls).
            unsafe { DestroyWindow(self.hwnd) };
            self.hwnd = null_mut();
        }
        if !self.state_ptr.is_null() {
            // SAFETY: Reclaiming boxed state and releasing GDI font/brush.
            let state = unsafe { Box::from_raw(self.state_ptr) };
            if !state.edit_font.is_null() {
                // SAFETY: Deleting owned edit font.
                unsafe { DeleteObject(state.edit_font) };
            }
            if !state.edit_bg_brush.is_null() {
                // SAFETY: Deleting owned edit background brush.
                unsafe { DeleteObject(state.edit_bg_brush) };
            }
            self.state_ptr = null_mut();
        }
    }
}

/// Renders any Settings page to an off-screen `LayeredSurface` for CI screenshot verification.
#[must_use]
pub fn render_settings_surface(
    vm: &SettingsRenderState,
    policy: &NotificationPolicyPreferences,
    logical_w: f64,
    logical_h: f64,
    scroll_y: i32,
    scale: f64,
) -> Option<LayeredSurface> {
    let w_px = (logical_w * scale).round() as i32;
    let h_px = (logical_h * scale).round() as i32;
    let mut surface = LayeredSurface::new(w_px, h_px)?;
    let _ = paint_settings_surface(
        &mut surface,
        vm,
        policy,
        scroll_y,
        SettingsHit::None,
        SettingsHit::None,
        false,
        None,
        scale,
    );
    Some(surface)
}

fn hide_bark_secret(st: &mut SettingsWindowState) {
    st.bark_revealed = false;
    st.bark_saved_reveal = false;
    if !st.hwnd_bark_edit.is_null() {
        st.syncing_edit = true;
        // SAFETY: Restoring password masking character on Bark EDIT control.
        unsafe { SendMessageW(st.hwnd_bark_edit, EM_SETPASSWORDCHAR, usize::from(b'*'), 0) };
        let draft = to_wide(&st.bark_draft);
        // SAFETY: Restoring user draft text after hiding saved secret.
        unsafe { SetWindowTextW(st.hwnd_bark_edit, draft.as_ptr()) };
        st.syncing_edit = false;
    }
}

fn btn_state(
    hit: SettingsHit,
    enabled: bool,
    hovered: SettingsHit,
    pressed: SettingsHit,
) -> TactileButtonState {
    if !enabled {
        TactileButtonState::Disabled
    } else if pressed == hit {
        TactileButtonState::Pressed
    } else if hovered == hit {
        TactileButtonState::Hover
    } else {
        TactileButtonState::Normal
    }
}

struct FontSet {
    brand: HFONT,
    page_title: HFONT,
    hero_title: HFONT,
    card_title: HFONT,
    big_pct: HFONT,
    nav: HFONT,
    nav_bold: HFONT,
    btn: HFONT,
    btn_sm: HFONT,
    body: HFONT,
    body_semi: HFONT,
    muted: HFONT,
    small: HFONT,
    tiny: HFONT,
}

impl FontSet {
    fn new(scale: f64, cjk: bool) -> Self {
        let s = |v: f64| -> i32 { (v * scale).round().max(8.0) as i32 };
        Self {
            brand: create_ui_font_for_lang(s(19.0), true, false, false),
            page_title: create_ui_font_for_lang(s(22.0), true, false, cjk),
            hero_title: create_ui_font_for_lang(s(21.0), true, false, false),
            card_title: create_ui_font_for_lang(s(15.5), false, true, cjk),
            big_pct: create_ui_font_for_lang(s(34.0), false, true, false),
            nav: create_ui_font_for_lang(s(13.5), false, false, cjk),
            nav_bold: create_ui_font_for_lang(s(13.5), true, false, cjk),
            btn: create_ui_font_for_lang(s(13.5), false, true, cjk),
            btn_sm: create_ui_font_for_lang(s(12.0), false, true, cjk),
            body: create_ui_font_for_lang(s(13.5), false, false, cjk),
            body_semi: create_ui_font_for_lang(s(13.5), false, true, cjk),
            muted: create_ui_font_for_lang(s(12.0), false, false, cjk),
            small: create_ui_font_for_lang(s(11.5), false, false, cjk),
            tiny: create_ui_font_for_lang(s(10.5), false, false, cjk),
        }
    }
}

impl Drop for FontSet {
    fn drop(&mut self) {
        let fonts = [
            self.brand,
            self.page_title,
            self.hero_title,
            self.card_title,
            self.big_pct,
            self.nav,
            self.nav_bold,
            self.btn,
            self.btn_sm,
            self.body,
            self.body_semi,
            self.muted,
            self.small,
            self.tiny,
        ];
        for f in fonts {
            if !f.is_null() {
                // SAFETY: Deleting temporary GDI font created by `FontSet::new`.
                unsafe { DeleteObject(f) };
            }
        }
    }
}

fn paint_settings_surface(
    surface: &mut LayeredSurface,
    vm: &SettingsRenderState,
    policy: &NotificationPolicyPreferences,
    scroll_y: i32,
    hovered: SettingsHit,
    pressed: SettingsHit,
    troubleshoot_expanded: bool,
    inline_add: Option<InlineAddKind>,
    scale: f64,
) -> SettingsLayout {
    let w = surface.width();
    let h = surface.height();
    let s = |v: f64| -> i32 { (v * scale).round() as i32 };
    let theme = UiTheme::for_mode(vm.dark);
    let copy = QuotaLocalization::new(vm.language);
    let cjk = vm.language != quotabar_model::CodexDisplayLanguage::English;
    let fonts = FontSet::new(scale, cjk);

    surface.clear(theme.surface.r, theme.surface.g, theme.surface.b, 255);

    let mut layout = SettingsLayout::empty();
    let sidebar_w = s(202.0);
    layout.sidebar_w = sidebar_w;
    layout.viewport_height = h;

    // Right page reading column geometry.
    let pad_x = s(28.0);
    let avail_w = (w - sidebar_w - pad_x * 2 - s(10.0)).max(s(320.0));
    let max_read_w = if vm.selected_page == SettingsPage::Account {
        s(940.0)
    } else {
        s(650.0)
    };
    let cw = avail_w.min(max_read_w);
    let cx = sidebar_w + pad_x;

    // First compute content height by painting from `y_start = s(26.0) - scroll_y`.
    let y_origin = s(26.0) - scroll_y;
    let end_y = match vm.selected_page {
        SettingsPage::Account => paint_account_page(
            surface,
            vm,
            &copy,
            &theme,
            &fonts,
            cx,
            y_origin,
            cw,
            hovered,
            pressed,
            troubleshoot_expanded,
            scale,
            &mut layout,
        ),
        SettingsPage::Display => paint_display_page(
            surface,
            vm,
            &copy,
            &theme,
            &fonts,
            cx,
            y_origin,
            cw,
            hovered,
            pressed,
            scale,
            &mut layout,
        ),
        SettingsPage::Reminders => paint_reminders_page(
            surface,
            vm,
            policy,
            &copy,
            &theme,
            &fonts,
            cx,
            y_origin,
            cw,
            hovered,
            pressed,
            inline_add,
            scale,
            &mut layout,
        ),
        SettingsPage::Mobile => paint_mobile_page(
            surface,
            vm,
            &copy,
            &theme,
            &fonts,
            cx,
            y_origin,
            cw,
            hovered,
            pressed,
            scale,
            &mut layout,
        ),
        SettingsPage::About => paint_about_page(
            surface,
            vm,
            &copy,
            &theme,
            &fonts,
            cx,
            y_origin,
            cw,
            hovered,
            pressed,
            scale,
            &mut layout,
        ),
    };

    layout.content_height = (end_y - y_origin) + s(48.0);
    layout.max_scroll = (layout.content_height - h).max(0);

    // Paint left sidebar on top so no scrolled content ever bleeds into the sidebar.
    surface.fill_round_rect(0, 0, sidebar_w, h, 0, theme.sidebar_bg, 255);
    surface.draw_vline(
        sidebar_w - 1,
        0,
        h,
        theme.card_border,
        theme.card_border_alpha,
    );

    // Sidebar brand header (42×42 theme-aware circular logo + bold QuotaBar + muted version).
    let logo_sz = s(42.0);
    let bx = s(20.0);
    let by = s(24.0);
    if let Some(logo) = assets::quota_icon(vm.dark).or_else(assets::application_logo) {
        surface.blit_rgba(logo, bx, by, logo_sz, logo_sz, true, 255);
    }
    surface.draw_text(
        "QuotaBar",
        bx + logo_sz + s(10.0),
        by + s(2.0),
        sidebar_w - bx - logo_sz - s(14.0),
        s(24.0),
        fonts.brand,
        theme.fg,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    surface.draw_text(
        &vm.version_badge,
        bx + logo_sz + s(10.0),
        by + s(24.0),
        sidebar_w - bx - logo_sz - s(14.0),
        s(18.0),
        fonts.muted,
        theme.muted,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );

    // 5 Sidebar Navigation Items.
    let nav_top = by + logo_sz + s(28.0);
    let nav_h = s(38.0);
    let nav_gap = s(4.0);
    for (idx, page) in SettingsPage::ALL.iter().enumerate() {
        let ny = nav_top + (idx as i32) * (nav_h + nav_gap);
        let nav_rect = UiRect::new(s(12.0), ny, sidebar_w - s(24.0), nav_h);
        let selected = *page == vm.selected_page;
        let hit = SettingsHit::Nav(idx);
        let state = btn_state(hit, true, hovered, pressed);
        let variant = if selected {
            TactileButtonVariant::Tertiary
        } else {
            TactileButtonVariant::Ghost
        };
        draw_tactile_button(
            surface, nav_rect, "", fonts.nav, variant, state, vm.dark, scale,
        );
        draw_nav_icon(
            surface,
            idx,
            nav_rect.x + s(12.0),
            nav_rect.y + (nav_h - s(16.0)) / 2,
            s(16.0),
            theme.fg,
        );
        surface.draw_text(
            page.label(&copy),
            nav_rect.x + s(38.0),
            nav_rect.y,
            nav_rect.w - s(44.0),
            nav_h,
            if selected { fonts.nav_bold } else { fonts.nav },
            theme.fg,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );
        layout.push(nav_rect, hit, true);
    }

    // Slim custom scrollbar on right edge.
    if layout.max_scroll > 0 {
        draw_slim_scrollbar(
            surface,
            w - s(10.0),
            s(12.0),
            h - s(24.0),
            layout.content_height,
            scroll_y,
            &theme,
            scale,
        );
    }

    layout
}

fn draw_page_header(
    surface: &mut LayeredSurface,
    title: &str,
    subtitle: &str,
    x: i32,
    y: i32,
    w: i32,
    theme: &UiTheme,
    fonts: &FontSet,
    scale: f64,
) -> i32 {
    let s = |v: f64| -> i32 { (v * scale).round() as i32 };
    surface.draw_text(
        title,
        x,
        y,
        w,
        s(30.0),
        fonts.page_title,
        theme.fg,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    surface.draw_text(
        subtitle,
        x,
        y + s(34.0),
        w,
        s(20.0),
        fonts.muted,
        theme.muted,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    );
    y + s(66.0)
}

fn paint_account_page(
    surface: &mut LayeredSurface,
    vm: &SettingsRenderState,
    copy: &QuotaLocalization,
    theme: &UiTheme,
    fonts: &FontSet,
    x: i32,
    y_start: i32,
    w: i32,
    hovered: SettingsHit,
    pressed: SettingsHit,
    troubleshoot_expanded: bool,
    scale: f64,
    layout: &mut SettingsLayout,
) -> i32 {
    let s = |v: f64| -> i32 { (v * scale).round() as i32 };
    let mut y = draw_page_header(
        surface,
        copy.text("Account & quota", "账户与额度", "帳戶與額度"),
        copy.text(
            "Manage your official Codex account and quota.",
            "管理官方 Codex 账号与额度。",
            "管理官方 Codex 帳號與額度。",
        ),
        x,
        y_start,
        w,
        theme,
        fonts,
        scale,
    );

    // Identity Card.
    let id_h = s(68.0);
    let id_card = UiRect::new(x, y, w, id_h);
    draw_card(surface, id_card, s(10.0), theme);
    let pad = s(16.0);
    let icon_sz = s(32.0);
    draw_account_circle_icon(
        surface,
        id_card.x + pad,
        id_card.y + (id_h - icon_sz) / 2,
        icon_sz,
        theme.muted,
    );
    let status_lines: Vec<&str> = vm.account_status.split('\n').collect();
    let status_line1 = status_lines.first().copied().unwrap_or("");
    let status_line2 = status_lines.get(1).copied().unwrap_or("");
    surface.draw_text(
        &vm.account_name,
        id_card.x + pad + icon_sz + s(12.0),
        id_card.y + s(12.0),
        w / 2,
        s(22.0),
        fonts.card_title,
        theme.fg,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    );
    surface.draw_text(
        status_line1,
        id_card.x + pad + icon_sz + s(12.0),
        id_card.y + s(36.0),
        w / 2,
        s(20.0),
        fonts.muted,
        theme.muted,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    );
    let right_badge = if !status_line2.is_empty() {
        status_line2
    } else if vm.signed_in && !vm.quota_state_text.is_empty() {
        vm.quota_state_text.as_str()
    } else {
        ""
    };
    if !right_badge.is_empty() {
        surface.draw_text(
            right_badge,
            id_card.x + w / 2,
            id_card.y + (id_h - s(20.0)) / 2,
            w / 2 - pad,
            s(20.0),
            fonts.muted,
            theme.muted,
            DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
        );
    }
    y += id_h + s(12.0);

    // AccountQuotaOverview (5h/7d cards + 7-day Token chart + Bank & Credits card).
    if let Some(overview) = &vm.account_overview {
        if !vm.quota_is_current {
            surface.draw_text(
                &vm.quota_state_text,
                x,
                y,
                w,
                s(20.0),
                fonts.muted,
                theme.muted,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
            y += s(26.0);
        }

        // 2-column Quota Metric Cards.
        let win_count = overview.quota_windows.len().max(1);
        let gap = s(14.0);
        let col_w = if win_count > 1 && w >= s(480.0) {
            (w - gap) / 2
        } else {
            w
        };
        let metric_h = s(146.0);
        for (idx, win) in overview.quota_windows.iter().enumerate() {
            let mx = if col_w < w {
                x + (idx as i32) * (col_w + gap)
            } else {
                x
            };
            let my = if col_w < w {
                y
            } else {
                y + (idx as i32) * (metric_h + gap)
            };
            let card = UiRect::new(mx, my, col_w, metric_h);
            draw_card(surface, card, s(10.0), theme);
            let ix = card.x + pad;
            let iw = card.w - pad * 2;
            surface.draw_text(
                &win.label,
                ix,
                card.y + s(14.0),
                iw,
                s(22.0),
                fonts.card_title,
                theme.fg,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
            let pct_color = if vm.quota_is_current {
                readable_quota_accent(win.remaining_percent, vm.dark)
            } else {
                theme.muted
            };
            surface.draw_text(
                &format!("{}%", win.remaining_percent),
                ix,
                card.y + s(40.0),
                iw,
                s(38.0),
                fonts.big_pct,
                pct_color,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
            // Blue progress bar matching AccountQuotaOverview.cs (#0065D8).
            let bar_y = card.y + s(86.0);
            let bar_h = s(6.0);
            surface.fill_round_rect(ix, bar_y, iw, bar_h, s(3.0), theme.track, 255);
            let fill_w = (f64::from(iw) * f64::from(win.remaining_percent.clamp(0, 100)) / 100.0)
                .round() as i32;
            if fill_w > 0 {
                surface.fill_round_rect(
                    ix,
                    bar_y,
                    fill_w.max(bar_h),
                    bar_h,
                    s(3.0),
                    theme.chart_blue,
                    255,
                );
            }
            if let Some(reset_row) = overview.window_reset_rows.get(idx) {
                surface.draw_text(
                    &reset_row.label,
                    ix,
                    card.y + s(102.0),
                    iw,
                    s(18.0),
                    fonts.small,
                    theme.muted,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                );
                surface.draw_text(
                    &reset_row.value,
                    ix,
                    card.y + s(122.0),
                    iw,
                    s(20.0),
                    fonts.small,
                    theme.muted,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                );
            }
        }
        y += if col_w < w {
            metric_h + gap
        } else {
            (win_count as i32) * (metric_h + gap)
        };

        // Side-by-side Token Usage Card (60%) + Bank & Credits Card (40%).
        let wide = w >= s(640.0);
        let token_w = if wide { (w * 58) / 100 } else { w };
        let bank_w = if wide { w - token_w - gap } else { w };
        let details_h = s(220.0);
        let token_card = UiRect::new(x, y, token_w, details_h);
        draw_card(surface, token_card, s(10.0), theme);
        if let Some(tok) = &overview.token_usage {
            let tx = token_card.x + pad;
            let tw = token_card.w - pad * 2;
            surface.draw_text(
                &tok.title,
                tx,
                token_card.y + s(14.0),
                tw / 2,
                s(24.0),
                fonts.card_title,
                theme.fg,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
            surface.draw_text(
                &tok.total_label,
                tx + tw / 2,
                token_card.y + s(14.0),
                tw / 2,
                s(24.0),
                fonts.muted,
                theme.muted,
                DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            );
            if !tok.days.is_empty() {
                let col_c = tok.days.len() as i32;
                let cw_day = tw / col_c.max(1);
                let max_tok = tok.days.iter().map(|d| d.tokens).max().unwrap_or(1).max(1);
                let chart_top = token_card.y + s(46.0);
                let max_bar_h = s(96.0);
                let bar_bottom = chart_top + s(18.0) + max_bar_h;
                for (i, day) in tok.days.iter().enumerate() {
                    let dx = tx + (i as i32) * cw_day;
                    let cnt = copy.compact_token_count(day.tokens.max(0));
                    surface.draw_text(
                        &cnt,
                        dx,
                        chart_top,
                        cw_day,
                        s(16.0),
                        fonts.tiny,
                        theme.fg,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    );
                    let bw = s(24.0).min(cw_day - s(10.0)).max(s(10.0));
                    let bx = dx + (cw_day - bw) / 2;
                    let bh = if day.tokens <= 0 {
                        s(2.0).max(2)
                    } else {
                        ((f64::from(max_bar_h) * (day.tokens as f64) / (max_tok as f64)).round()
                            as i32)
                            .clamp(s(4.0), max_bar_h)
                    };
                    let col = if day.tokens > 0 {
                        theme.chart_blue
                    } else {
                        theme.detail_border
                    };
                    surface.fill_round_rect(bx, bar_bottom - bh, bw, bh, s(3.0), col, 255);
                    surface.draw_text(
                        &day.label,
                        dx,
                        bar_bottom + s(6.0),
                        cw_day,
                        s(16.0),
                        fonts.tiny,
                        theme.muted,
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    );
                }
            }
            surface.draw_text(
                &tok.delay_note,
                tx,
                token_card.y + details_h - s(28.0),
                tw,
                s(18.0),
                fonts.tiny,
                theme.muted,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            );
        }

        let bank_card = if wide {
            UiRect::new(x + token_w + gap, y, bank_w, details_h)
        } else {
            UiRect::new(x, y + details_h + gap, bank_w, details_h)
        };
        draw_card(surface, bank_card, s(10.0), theme);
        let bx = bank_card.x + pad;
        let bw = bank_card.w - pad * 2;
        surface.draw_text(
            copy.text(
                "Bank & credits",
                "Bank 权益与 Credits",
                "Bank 權益與 Credits",
            ),
            bx,
            bank_card.y + s(14.0),
            bw,
            s(24.0),
            fonts.card_title,
            theme.fg,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        let mut by = bank_card.y + s(46.0);
        for row in overview.bank_rows.iter().take(5) {
            surface.draw_text(
                &row.label,
                bx,
                by,
                bw / 2,
                s(24.0),
                fonts.small,
                theme.fg,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            );
            surface.draw_text(
                &row.value,
                bx + bw / 2,
                by,
                bw / 2,
                s(24.0),
                fonts.small,
                theme.muted,
                DT_RIGHT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            );
            by += s(28.0);
        }
        if let Some(credits) = &overview.credits_summary {
            surface.draw_text(
                "Credits",
                bx,
                by,
                bw / 2,
                s(24.0),
                fonts.small,
                theme.fg,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
            surface.draw_text(
                credits,
                bx + bw / 2,
                by,
                bw / 2,
                s(24.0),
                fonts.small,
                theme.fg,
                DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
            );
        }
        y = bank_card.y + bank_card.h + s(14.0);
    }

    // Account action buttons.
    let btn_h = s(38.0);
    let mut bx = x;
    if vm.signed_in {
        let r_txt = copy.text("Refresh", "刷新", "重新整理");
        let r_w = (surface.measure_text_width(r_txt, fonts.btn) + s(40.0)).max(s(96.0));
        let r_rect = UiRect::new(bx, y, r_w, btn_h);
        draw_tactile_button(
            surface,
            r_rect,
            r_txt,
            fonts.btn,
            TactileButtonVariant::Primary,
            btn_state(SettingsHit::AccRefresh, true, hovered, pressed),
            vm.dark,
            scale,
        );
        layout.push(r_rect, SettingsHit::AccRefresh, true);
        bx += r_w + s(12.0);

        let d_txt = copy.text("Quota details", "额度详情", "額度詳情");
        let d_w = (surface.measure_text_width(d_txt, fonts.btn) + s(38.0)).max(s(110.0));
        let d_rect = UiRect::new(bx, y, d_w, btn_h);
        draw_tactile_button(
            surface,
            d_rect,
            d_txt,
            fonts.btn,
            TactileButtonVariant::Secondary,
            btn_state(SettingsHit::AccDetails, true, hovered, pressed),
            vm.dark,
            scale,
        );
        layout.push(d_rect, SettingsHit::AccDetails, true);
        y += btn_h + s(10.0);

        let lo_txt = copy.text("Sign out", "退出账号", "登出帳號");
        let lo_w = (surface.measure_text_width(lo_txt, fonts.btn) + s(28.0)).max(s(90.0));
        let lo_rect = UiRect::new(x, y, lo_w, s(32.0));
        draw_tactile_button(
            surface,
            lo_rect,
            lo_txt,
            fonts.btn,
            TactileButtonVariant::Ghost,
            btn_state(SettingsHit::AccLogout, true, hovered, pressed),
            vm.dark,
            scale,
        );
        layout.push(lo_rect, SettingsHit::AccLogout, true);
        y += s(32.0) + s(12.0);
    } else {
        let l_txt = copy.text("Sign in", "登录", "登入");
        let l_w = (surface.measure_text_width(l_txt, fonts.btn) + s(42.0)).max(s(100.0));
        let l_rect = UiRect::new(bx, y, l_w, btn_h);
        draw_tactile_button(
            surface,
            l_rect,
            l_txt,
            fonts.btn,
            TactileButtonVariant::Primary,
            btn_state(SettingsHit::AccLogin, true, hovered, pressed),
            vm.dark,
            scale,
        );
        layout.push(l_rect, SettingsHit::AccLogin, true);
        bx += l_w + s(12.0);

        let c_txt = copy.text("Cancel", "取消", "取消");
        let c_w = (surface.measure_text_width(c_txt, fonts.btn) + s(32.0)).max(s(88.0));
        let c_rect = UiRect::new(bx, y, c_w, btn_h);
        draw_tactile_button(
            surface,
            c_rect,
            c_txt,
            fonts.btn,
            TactileButtonVariant::Secondary,
            btn_state(SettingsHit::AccCancel, true, hovered, pressed),
            vm.dark,
            scale,
        );
        layout.push(c_rect, SettingsHit::AccCancel, true);
        y += btn_h + s(18.0);
    }

    // Collapsible Troubleshooting card.
    let ts_h = if troubleshoot_expanded {
        s(116.0)
    } else {
        s(48.0)
    };
    let ts_card = UiRect::new(x, y, w, ts_h);
    draw_card(surface, ts_card, s(10.0), theme);
    let ts_header = UiRect::new(ts_card.x, ts_card.y, ts_card.w, s(48.0));
    draw_disclosure_chevron(
        surface,
        f64::from(ts_card.x + s(22.0)),
        f64::from(ts_card.y + s(24.0)),
        8.0 * scale,
        troubleshoot_expanded,
        theme.fg,
    );
    surface.draw_text(
        copy.text("Troubleshooting", "故障排查", "疑難排解"),
        ts_card.x + s(38.0),
        ts_card.y,
        w - s(54.0),
        s(48.0),
        fonts.body_semi,
        theme.fg,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    layout.push(ts_header, SettingsHit::AccTroubleshootToggle, true);

    if troubleshoot_expanded {
        surface.draw_text(
            copy.text(
                "Restart the bundled runtime if quota updates stop working.",
                "额度持续无法更新时，可重新加载内嵌运行时。",
                "額度持續無法更新時，可重新載入內嵌執行環境。",
            ),
            ts_card.x + pad,
            ts_card.y + s(46.0),
            w - pad * 2,
            s(20.0),
            fonts.muted,
            theme.muted,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );
        let rel_txt = copy.text("Reload runtime", "重新加载运行时", "重新載入執行環境");
        let rel_w = (surface.measure_text_width(rel_txt, fonts.btn) + s(32.0)).max(s(140.0));
        let rel_rect = UiRect::new(ts_card.x + pad, ts_card.y + s(70.0), rel_w, s(34.0));
        draw_tactile_button(
            surface,
            rel_rect,
            rel_txt,
            fonts.btn,
            TactileButtonVariant::Secondary,
            btn_state(SettingsHit::AccReload, true, hovered, pressed),
            vm.dark,
            scale,
        );
        layout.push(rel_rect, SettingsHit::AccReload, true);
    }
    y += ts_h + s(14.0);

    surface.draw_text(
        copy.text(
            "Credentials stay in a local isolated account folder.",
            "凭据保存在本机隔离账号目录。",
            "憑證儲存在本機隔離帳號目錄。",
        ),
        x,
        y,
        w,
        s(20.0),
        fonts.muted,
        theme.muted,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    y + s(28.0)
}

fn draw_dropdown(
    surface: &mut LayeredSurface,
    rect: UiRect,
    value: &str,
    font: HFONT,
    hovered: bool,
    theme: &UiTheme,
    scale: f64,
) {
    let s = |v: f64| -> i32 { (v * scale).round() as i32 };
    let fill = if hovered {
        if theme.dark {
            RgbColor::new(50, 54, 64)
        } else {
            RgbColor::new(244, 246, 250)
        }
    } else if theme.dark {
        RgbColor::new(40, 44, 52)
    } else {
        RgbColor::new(246, 247, 249)
    };
    surface.fill_round_rect(rect.x, rect.y, rect.w, rect.h, s(6.0), fill, 255);
    surface.stroke_round_rect(
        rect.x,
        rect.y,
        rect.w,
        rect.h,
        s(6.0),
        theme.input_border,
        220,
    );
    surface.draw_text(
        value,
        rect.x + s(10.0),
        rect.y,
        rect.w - s(30.0),
        rect.h,
        font,
        theme.fg,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    );
    draw_chevron_down(
        surface,
        f64::from(rect.x + rect.w - s(14.0)),
        f64::from(rect.y + rect.h / 2),
        7.0 * scale,
        theme.muted,
    );
}

fn paint_display_page(
    surface: &mut LayeredSurface,
    vm: &SettingsRenderState,
    copy: &QuotaLocalization,
    theme: &UiTheme,
    fonts: &FontSet,
    x: i32,
    y_start: i32,
    w: i32,
    hovered: SettingsHit,
    _pressed: SettingsHit,
    scale: f64,
    layout: &mut SettingsLayout,
) -> i32 {
    let s = |v: f64| -> i32 { (v * scale).round() as i32 };
    let mut y = draw_page_header(
        surface,
        copy.text("Display", "显示", "顯示"),
        copy.text(
            "Appearance, language and everyday behavior.",
            "外观、语言和日常行为。",
            "外觀、語言和日常行為。",
        ),
        x,
        y_start,
        w,
        theme,
        fonts,
        scale,
    );

    let pad = s(18.0);

    // Section 1: Appearance.
    surface.draw_text(
        copy.text("Appearance", "外观", "外觀"),
        x,
        y,
        w,
        s(20.0),
        fonts.muted,
        theme.muted,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    y += s(26.0);

    let app_h = s(116.0);
    let app_card = UiRect::new(x, y, w, app_h);
    draw_card(surface, app_card, s(10.0), theme);
    let dd_w = s(170.0);
    let dd_h = s(32.0);
    let dd_x = app_card.x + w - pad - dd_w;

    // Theme row.
    let r1_y = app_card.y + s(16.0);
    surface.draw_text(
        copy.text("Theme", "主题", "主題"),
        app_card.x + pad,
        r1_y,
        dd_x - app_card.x - pad - s(12.0),
        dd_h,
        fonts.body,
        theme.fg,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    let theme_label = match vm.theme_pref.as_str() {
        "light" => copy.text("Light", "浅色", "淺色"),
        "dark" => copy.text("Dark", "深色", "深色"),
        _ => copy.text("System theme", "跟随系统主题", "跟隨系統主題"),
    };
    let theme_dd = UiRect::new(dd_x, r1_y, dd_w, dd_h);
    draw_dropdown(
        surface,
        theme_dd,
        theme_label,
        fonts.body,
        hovered == SettingsHit::DispThemeDropdown,
        theme,
        scale,
    );
    layout.push(theme_dd, SettingsHit::DispThemeDropdown, true);

    // Language row.
    let r2_y = app_card.y + s(66.0);
    surface.draw_text(
        copy.text("Language", "语言", "語言"),
        app_card.x + pad,
        r2_y,
        dd_x - app_card.x - pad - s(12.0),
        dd_h,
        fonts.body,
        theme.fg,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    let lang_label = match vm.language_pref.as_str() {
        "zh-CN" => "简体中文",
        "zh-TW" => "繁體中文",
        "en" => "English",
        _ => copy.text("System language", "跟随系统语言", "跟隨系統語言"),
    };
    let lang_dd = UiRect::new(dd_x, r2_y, dd_w, dd_h);
    draw_dropdown(
        surface,
        lang_dd,
        lang_label,
        fonts.body,
        hovered == SettingsHit::DispLangDropdown,
        theme,
        scale,
    );
    layout.push(lang_dd, SettingsHit::DispLangDropdown, true);
    y += app_h + s(22.0);

    // Section 2: Everyday behavior (常驻入口).
    surface.draw_text(
        copy.text("Everyday behavior", "常驻入口", "常駐入口"),
        x,
        y,
        w,
        s(20.0),
        fonts.muted,
        theme.muted,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    y += s(26.0);

    let row_h = s(48.0);
    let gen_h = row_h * 4 + s(20.0);
    let gen_card = UiRect::new(x, y, w, gen_h);
    draw_card(surface, gen_card, s(10.0), theme);
    let toggle_x = gen_card.x + w - pad - s(38.0);
    let mut ry = gen_card.y + s(10.0);

    // Row 1: Show floating button.
    surface.draw_text(
        copy.text("Show floating button", "显示悬浮按钮", "顯示懸浮按鈕"),
        gen_card.x + pad,
        ry,
        toggle_x - gen_card.x - pad - s(12.0),
        row_h,
        fonts.body,
        theme.fg,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    let t_float = draw_toggle_switch(
        surface,
        toggle_x,
        ry + (row_h - s(22.0)) / 2,
        vm.floating_enabled,
        true,
        theme,
        scale,
    );
    layout.push(t_float, SettingsHit::DispFloatingToggle, true);
    ry += row_h;

    // Row 2: Background transparency slider.
    let val_w = s(44.0);
    let slider_w = s(180.0);
    let val_x = gen_card.x + w - pad - val_w;
    let slider_x = val_x - slider_w - s(12.0);
    surface.draw_text(
        copy.text("Background transparency", "背景透明度", "背景透明度"),
        gen_card.x + pad,
        ry,
        slider_x - gen_card.x - pad - s(12.0),
        row_h,
        fonts.body,
        theme.fg,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    let track_h = s(4.0).max(3);
    let track_y = ry + (row_h - track_h) / 2;
    surface.fill_round_rect(
        slider_x,
        track_y,
        slider_w,
        track_h,
        track_h / 2,
        theme.track,
        255,
    );
    let pct = vm.floating_transparency.min(100);
    let fill_w = (f64::from(slider_w) * f64::from(pct) / 100.0).round() as i32;
    if fill_w > 0 {
        surface.fill_round_rect(
            slider_x,
            track_y,
            fill_w,
            track_h,
            track_h / 2,
            theme.chart_blue,
            255,
        );
    }
    let thumb_cx = f64::from(slider_x + fill_w);
    let thumb_cy = f64::from(ry + row_h / 2);
    surface.fill_circle(
        thumb_cx,
        thumb_cy + 1.0 * scale,
        8.5 * scale,
        RgbColor::new(0, 0, 0),
        34,
    );
    surface.fill_circle(
        thumb_cx,
        thumb_cy,
        8.5 * scale,
        RgbColor::new(255, 255, 255),
        255,
    );
    surface.stroke_circle(
        thumb_cx,
        thumb_cy,
        8.5 * scale,
        1.2 * scale,
        theme.input_border,
        220,
    );
    let slider_hit = UiRect::new(
        slider_x - s(8.0),
        ry + s(6.0),
        slider_w + s(16.0),
        row_h - s(12.0),
    );
    layout.slider_track = UiRect::new(slider_x, track_y, slider_w, track_h);
    layout.push(slider_hit, SettingsHit::DispTransparencySlider, true);

    surface.draw_text(
        &format!("{pct}%"),
        val_x,
        ry,
        val_w,
        row_h,
        fonts.body,
        theme.fg,
        DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
    );
    ry += row_h;

    // Row 3: Show quota in tray.
    surface.draw_text(
        copy.text("Show quota in tray", "托盘显示额度", "系統匣顯示額度"),
        gen_card.x + pad,
        ry,
        toggle_x - gen_card.x - pad - s(12.0),
        row_h,
        fonts.body,
        theme.fg,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    let t_tray = draw_toggle_switch(
        surface,
        toggle_x,
        ry + (row_h - s(22.0)) / 2,
        vm.show_quota_in_tray,
        true,
        theme,
        scale,
    );
    layout.push(t_tray, SettingsHit::DispTrayQuotaToggle, true);
    ry += row_h;

    // Row 4: Launch at login.
    surface.draw_text(
        copy.text("Launch at login", "登录时启动", "登入時啟動"),
        gen_card.x + pad,
        ry,
        toggle_x - gen_card.x - pad - s(12.0),
        row_h,
        fonts.body,
        theme.fg,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    let t_start = draw_toggle_switch(
        surface,
        toggle_x,
        ry + (row_h - s(22.0)) / 2,
        vm.launch_at_login,
        true,
        theme,
        scale,
    );
    layout.push(t_start, SettingsHit::DispStartupToggle, true);

    y + gen_h + s(20.0)
}

fn paint_reminders_page(
    surface: &mut LayeredSurface,
    vm: &SettingsRenderState,
    policy: &NotificationPolicyPreferences,
    copy: &QuotaLocalization,
    theme: &UiTheme,
    fonts: &FontSet,
    x: i32,
    y_start: i32,
    w: i32,
    hovered: SettingsHit,
    pressed: SettingsHit,
    inline_add: Option<InlineAddKind>,
    scale: f64,
    layout: &mut SettingsLayout,
) -> i32 {
    let s = |v: f64| -> i32 { (v * scale).round() as i32 };
    let mut y = draw_page_header(
        surface,
        copy.text("Quota moods & management", "提醒设置", "提醒設定"),
        copy.text(
            "Make quota status, reminders and interactions work for you.",
            "管理额度相关的表情、提醒和互动效果。",
            "管理額度相關的表情、提醒和互動效果。",
        ),
        x,
        y_start,
        w,
        theme,
        fonts,
        scale,
    );

    let pad = s(16.0);

    // Card 1: 3-Column Master Channel Toggles.
    let master_h = s(76.0);
    let master_card = UiRect::new(x, y, w, master_h);
    draw_card(surface, master_card, s(10.0), theme);
    let col_w = (w - pad * 2) / 3;
    let master_titles = [
        copy.text("Bubble notifications", "气泡通知", "氣泡通知"),
        copy.text("System notifications", "系统通知", "系統通知"),
        copy.text("Mobile push", "手机推送通知", "手機推播通知"),
    ];
    let master_notes = [
        copy.text("Independent channel", "独立接收渠道", "獨立接收管道"),
        copy.text(
            "System notification settings",
            "由系统设置控制显示",
            "由系統設定控制顯示",
        ),
        if vm.bark_has_key {
            copy.text("Configured", "已配置", "已設定")
        } else {
            copy.text("Not configured", "未配置", "未設定")
        },
    ];
    for (idx, ch) in ALL_CHANNELS.iter().enumerate() {
        let cx = master_card.x + pad + (idx as i32) * col_w;
        let tw = surface.measure_text_width(master_titles[idx], fonts.body_semi);
        surface.draw_text(
            master_titles[idx],
            cx,
            master_card.y + s(14.0),
            (col_w - s(52.0)).max(60),
            s(24.0),
            fonts.body_semi,
            theme.fg,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );
        let tx = (cx + tw + s(8.0)).min(cx + col_w - s(46.0));
        let enabled = *ch != NotificationChannel::Mobile || vm.bark_has_key;
        let t_rect = draw_toggle_switch(
            surface,
            tx,
            master_card.y + s(15.0),
            vm.enabled_channels.contains(ch),
            enabled,
            theme,
            scale,
        );
        layout.push(t_rect, SettingsHit::RemMaster(idx), enabled);
        surface.draw_text(
            master_notes[idx],
            cx,
            master_card.y + s(44.0),
            col_w - s(10.0),
            s(20.0),
            fonts.small,
            theme.muted,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );
    }
    y += master_h + s(12.0);

    // Card 2: 5×3 Reminder Content Matrix + Dynamic Threshold Chips.
    let col_ch_w = s(64.0);
    let ch_col0_x = x + w - pad - col_ch_w * 3;
    let label_area_w = (ch_col0_x - x - pad - s(12.0)).max(s(220.0));

    // Pre-calculate heights for the 5 category rows (dynamic chip rows may be slightly taller).
    let row_heights = [s(52.0), s(52.0), s(74.0), s(74.0), s(52.0)];
    let matrix_header_h = s(60.0);
    let matrix_h = pad + matrix_header_h + row_heights.iter().sum::<i32>() + pad;
    let matrix_card = UiRect::new(x, y, w, matrix_h);
    draw_card(surface, matrix_card, s(10.0), theme);

    let mut my = matrix_card.y + pad;
    surface.draw_text(
        copy.text("Reminder content", "提醒内容", "提醒內容"),
        matrix_card.x + pad,
        my,
        label_area_w,
        s(22.0),
        fonts.body_semi,
        theme.fg,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    surface.draw_text(
        copy.text(
            "Choose channels per reminder; uncheck all to disable.",
            "为每类提醒选择渠道，全部取消即关闭。",
            "為每類提醒選擇管道，全部取消即關閉。",
        ),
        matrix_card.x + pad,
        my + s(24.0),
        label_area_w,
        s(20.0),
        fonts.small,
        theme.muted,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    );

    let ch_names = [
        copy.text("Bubble", "气泡", "氣泡"),
        copy.text("System", "系统", "系統"),
        copy.text("Mobile", "手机", "手機"),
    ];
    let select_all_txt = copy.text("Select all", "全选", "全選");
    for (ci, ch) in ALL_CHANNELS.iter().enumerate() {
        let cx = ch_col0_x + (ci as i32) * col_ch_w;
        surface.draw_text(
            ch_names[ci],
            cx,
            my,
            col_ch_w,
            s(18.0),
            fonts.small,
            theme.muted,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        let sa_w = s(50.0);
        let sa_rect = UiRect::new(cx + (col_ch_w - sa_w) / 2, my + s(22.0), sa_w, s(26.0));
        let ch_on = vm.enabled_channels.contains(ch);
        draw_tactile_button(
            surface,
            sa_rect,
            select_all_txt,
            fonts.btn_sm,
            TactileButtonVariant::Tertiary,
            btn_state(SettingsHit::RemColAll(ci), ch_on, hovered, pressed),
            vm.dark,
            scale,
        );
        layout.push(sa_rect, SettingsHit::RemColAll(ci), ch_on);
    }
    my += matrix_header_h;

    let cat_titles = [
        copy.text("Quota depleted", "额度耗尽", "額度耗盡"),
        copy.text("Quota restored", "额度恢复", "額度恢復"),
        copy.text("Quota low", "额度偏低", "額度偏低"),
        copy.text("Bank expiry", "Bank 到期提醒", "Bank 到期提醒"),
        copy.text("Software update", "软件有新版本", "軟體有新版本"),
    ];
    let cat_hints = [
        copy.text(
            "When either quota window runs out.",
            "任一额度周期耗尽时提醒。",
            "任一額度週期耗盡時提醒。",
        ),
        copy.text(
            "After confirmed recovery; animation is separate.",
            "确认恢复后提醒，庆祝动画独立。",
            "確認恢復後提醒，慶祝動畫獨立。",
        ),
        copy.text(
            "Each percentage alerts once per quota cycle.",
            "每个百分比在单个额度周期内提醒一次。",
            "每個百分比在單個額度週期內提醒一次。",
        ),
        copy.text(
            "Modify hours or add/remove reminders.",
            "可修改小时数，或增减提醒数量。",
            "可修改小時數，或增減提醒數量。",
        ),
        copy.text(
            "Respects skipped versions and remind later.",
            "遵循跳过版本和稍后提醒设置。",
            "遵循略過版本與稍後提醒設定。",
        ),
    ];

    let cb_sz = s(18.0);
    for (ri, cat) in MATRIX_CATEGORIES.iter().enumerate() {
        let rh = row_heights[ri];
        let lx = matrix_card.x + pad;
        let is_low = *cat == NotificationCategory::QuotaLow;
        let is_bank = *cat == NotificationCategory::BankExpiring72h;

        if is_low || is_bank {
            let title_w = surface.measure_text_width(cat_titles[ri], fonts.body_semi) + s(10.0);
            surface.draw_text(
                cat_titles[ri],
                lx,
                my + s(4.0),
                title_w,
                s(26.0),
                fonts.body_semi,
                theme.fg,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
            // Draw dynamic threshold chips inline next to title.
            let values = if is_low {
                &vm.low_thresholds
            } else {
                &vm.bank_hours
            };
            let unit = if is_low {
                "%"
            } else {
                copy.text("h", "小时", "小時")
            };
            let mut chip_x = lx + title_w;
            let chip_y = my + s(3.0);
            let chip_h = s(28.0);
            for &val in values.iter().take(5) {
                let chip_txt = format!("{val} {unit}  ×");
                let chip_w =
                    (surface.measure_text_width(&chip_txt, fonts.small) + s(18.0)).max(s(58.0));
                if chip_x + chip_w > ch_col0_x - s(36.0) {
                    break;
                }
                let chip_rect = UiRect::new(chip_x, chip_y, chip_w, chip_h);
                surface.fill_round_rect(
                    chip_rect.x,
                    chip_rect.y,
                    chip_rect.w,
                    chip_rect.h,
                    s(6.0),
                    theme.input_bg,
                    255,
                );
                surface.stroke_round_rect(
                    chip_rect.x,
                    chip_rect.y,
                    chip_rect.w,
                    chip_rect.h,
                    s(6.0),
                    theme.card_border,
                    theme.card_border_alpha + 24,
                );
                surface.draw_text(
                    &chip_txt,
                    chip_rect.x,
                    chip_rect.y,
                    chip_rect.w,
                    chip_rect.h,
                    fonts.small,
                    theme.fg,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                );
                let hit = if is_low {
                    SettingsHit::RemRemoveLow(val)
                } else {
                    SettingsHit::RemRemoveBank(val)
                };
                layout.push(chip_rect, hit, true);
                chip_x += chip_w + s(6.0);
            }

            let target_add = if is_low {
                InlineAddKind::Low
            } else {
                InlineAddKind::Bank
            };
            if inline_add == Some(target_add) && chip_x + s(58.0) <= ch_col0_x - s(8.0) {
                let box_rect = UiRect::new(chip_x, chip_y, s(56.0), chip_h);
                surface.fill_round_rect(
                    box_rect.x,
                    box_rect.y,
                    box_rect.w,
                    box_rect.h,
                    s(6.0),
                    theme.input_bg,
                    255,
                );
                surface.stroke_round_rect(
                    box_rect.x,
                    box_rect.y,
                    box_rect.w,
                    box_rect.h,
                    s(6.0),
                    theme.chart_blue,
                    255,
                );
                layout.inline_add_rect = Some(box_rect);
                chip_x += s(62.0);
            }

            let add_rect = UiRect::new(chip_x, chip_y, s(28.0), chip_h);
            let add_hit = if is_low {
                SettingsHit::RemAddLow
            } else {
                SettingsHit::RemAddBank
            };
            let can_add = values.len() < 32;
            draw_tactile_button(
                surface,
                add_rect,
                "+",
                fonts.btn_sm,
                TactileButtonVariant::Tertiary,
                btn_state(add_hit, can_add, hovered, pressed),
                vm.dark,
                scale,
            );
            layout.push(add_rect, add_hit, can_add);

            surface.draw_text(
                cat_hints[ri],
                lx,
                my + s(38.0),
                label_area_w,
                s(20.0),
                fonts.small,
                theme.muted,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            );
        } else {
            surface.draw_text(
                cat_titles[ri],
                lx,
                my + s(4.0),
                label_area_w,
                s(22.0),
                fonts.body_semi,
                theme.fg,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            );
            surface.draw_text(
                cat_hints[ri],
                lx,
                my + s(26.0),
                label_area_w,
                s(20.0),
                fonts.small,
                theme.muted,
                DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            );
        }

        // 3 channel checkmark boxes.
        for (ci, ch) in ALL_CHANNELS.iter().enumerate() {
            let cx = ch_col0_x + (ci as i32) * col_ch_w + (col_ch_w - cb_sz) / 2;
            let cy = my + s(10.0);
            let checked = if *cat == NotificationCategory::BankExpiring72h {
                policy.bank_channel_selected(*ch)
            } else {
                Some(policy.rules.get(cat).is_some_and(|set| set.contains(ch)))
            };
            let ch_on = vm.enabled_channels.contains(ch);
            let rect = draw_checkbox(surface, cx, cy, cb_sz, checked, ch_on, vm.dark, scale);
            layout.push(rect, SettingsHit::RemCell(ri, ci), ch_on);
        }

        my += rh;
    }
    y += matrix_h + s(14.0);

    // Send test notification + row of bubble action buttons.
    let btn_h = s(38.0);
    let test_txt = copy.text("Send test notification", "发送测试通知", "傳送測試通知");
    let test_w = (surface.measure_text_width(test_txt, fonts.btn) + s(36.0)).max(s(132.0));
    let test_rect = UiRect::new(x, y, test_w, btn_h);
    let can_test = !vm.enabled_channels.is_empty();
    draw_tactile_button(
        surface,
        test_rect,
        test_txt,
        fonts.btn,
        TactileButtonVariant::Primary,
        btn_state(SettingsHit::RemTest, can_test, hovered, pressed),
        vm.dark,
        scale,
    );
    layout.push(test_rect, SettingsHit::RemTest, can_test);
    y += btn_h + s(8.0);

    surface.draw_text(
        copy.text(
            "Tests use the enabled channel switches above, independently of category selections.",
            "按上方已开启的渠道测试，不受分类勾选影响。",
            "依上方已開啟的管道測試，不受分類勾選影響。",
        ),
        x,
        y,
        w,
        s(20.0),
        fonts.small,
        theme.muted,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    );
    y += s(28.0);

    let pause_txt = if vm.bubbles_paused {
        copy.text("Resume bubbles", "恢复气泡", "恢復氣泡")
    } else {
        copy.text("Pause bubbles 1 hour", "暂停气泡1小时", "暫停氣泡1小時")
    };
    let prev_txt = copy.text("Preview bubble", "预览气泡", "預覽氣泡");
    let msg_txt = copy.text("Messages", "消息提醒", "訊息提醒");
    let mut bx = x;
    for (txt, hit, variant) in [
        (
            pause_txt,
            SettingsHit::RemPause,
            TactileButtonVariant::Primary,
        ),
        (
            prev_txt,
            SettingsHit::RemPreviewBubble,
            TactileButtonVariant::Secondary,
        ),
        (
            msg_txt,
            SettingsHit::RemOpenMessages,
            TactileButtonVariant::Secondary,
        ),
    ] {
        let bw = (surface.measure_text_width(txt, fonts.btn) + s(34.0)).max(s(104.0));
        let r = UiRect::new(bx, y, bw, btn_h);
        draw_tactile_button(
            surface,
            r,
            txt,
            fonts.btn,
            variant,
            btn_state(hit, true, hovered, pressed),
            vm.dark,
            scale,
        );
        layout.push(r, hit, true);
        bx += bw + s(12.0);
    }
    y += btn_h + s(10.0);

    surface.draw_text(
        copy.text(
            "Pause affects bubbles only. Enabling a channel does not replay past reminders.",
            "暂停仅影响气泡，开启渠道不补发历史提醒。手机推送请在手机推送页配置。",
            "暫停僅影響氣泡，開啟管道不補發歷史提醒。手機推播請在手機推播頁設定。",
        ),
        x,
        y,
        w,
        s(20.0),
        fonts.small,
        theme.muted,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    );
    y += s(28.0);

    if !vm.floating_enabled {
        let ef_txt = copy.text("Enable floating button", "开启悬浮按钮", "開啟懸浮按鈕");
        let ef_w = (surface.measure_text_width(ef_txt, fonts.btn) + s(32.0)).max(s(132.0));
        let ef_rect = UiRect::new(x, y, ef_w, btn_h);
        draw_tactile_button(
            surface,
            ef_rect,
            ef_txt,
            fonts.btn,
            TactileButtonVariant::Secondary,
            btn_state(SettingsHit::RemEnableFloating, true, hovered, pressed),
            vm.dark,
            scale,
        );
        layout.push(ef_rect, SettingsHit::RemEnableFloating, true);
        y += btn_h + s(12.0);
    }

    if vm.policy_load_failed {
        let rp_txt = copy.text(
            "Retry reminder settings",
            "重试加载提醒设置",
            "重試載入提醒設定",
        );
        let rp_w = (surface.measure_text_width(rp_txt, fonts.btn) + s(32.0)).max(s(156.0));
        let rp_rect = UiRect::new(x, y, rp_w, btn_h);
        draw_tactile_button(
            surface,
            rp_rect,
            rp_txt,
            fonts.btn,
            TactileButtonVariant::Secondary,
            btn_state(SettingsHit::RemRetryPolicy, true, hovered, pressed),
            vm.dark,
            scale,
        );
        layout.push(rp_rect, SettingsHit::RemRetryPolicy, true);
        y += btn_h + s(12.0);
    }

    // Card 3: Mood Mode + 5 Battery Characters Legend + Celebration Preview.
    let mood_h = s(238.0);
    let mood_card = UiRect::new(x, y, w, mood_h);
    draw_card(surface, mood_card, s(10.0), theme);
    let toggle_x = mood_card.x + w - pad - s(38.0);
    let mut cy = mood_card.y + s(16.0);

    surface.draw_text(
        copy.text("Quota mood mode", "额度表情模式", "額度表情模式"),
        mood_card.x + pad,
        cy,
        toggle_x - mood_card.x - pad - s(12.0),
        s(22.0),
        fonts.body_semi,
        theme.fg,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    let t_mood = draw_toggle_switch(surface, toggle_x, cy, vm.moods_enabled, true, theme, scale);
    layout.push(t_mood, SettingsHit::RemMoodsToggle, true);
    surface.draw_text(
        copy.text(
            "Show the battery character for your current quota.",
            "根据当前额度状态，显示对应的电池表情。",
            "根據目前額度狀態，顯示對應的電池表情。",
        ),
        mood_card.x + pad,
        cy + s(24.0),
        w - pad * 2,
        s(18.0),
        fonts.small,
        theme.muted,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );

    // 5 battery characters legend row.
    let moods = [
        (QuotaMood::Good, copy.text("Good", "充足", "充足")),
        (QuotaMood::Low, copy.text("Low", "偏低", "偏低")),
        (QuotaMood::Exhausted, copy.text("Empty", "耗尽", "耗盡")),
        (
            QuotaMood::Unavailable,
            copy.text("Unavailable", "不可用", "無法使用"),
        ),
        (QuotaMood::Recovered, copy.text("Restored", "恢复", "恢復")),
    ];
    let item_w = s(68.0);
    let m_icon = s(36.0);
    let m_y = cy + s(50.0);
    for (idx, (mood, lbl)) in moods.iter().enumerate() {
        let mx = mood_card.x + pad + (idx as i32) * item_w;
        draw_mood_mascot(
            surface,
            mx + (item_w - m_icon) / 2,
            m_y,
            m_icon,
            *mood,
            *mood == QuotaMood::Recovered,
            vm.dark,
        );
        surface.draw_text(
            lbl,
            mx,
            m_y + m_icon + s(4.0),
            item_w,
            s(16.0),
            fonts.tiny,
            theme.fg,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
    }

    cy = m_y + m_icon + s(30.0);
    surface.draw_hline(
        mood_card.x + pad,
        cy,
        w - pad * 2,
        theme.card_border,
        theme.card_border_alpha,
    );
    cy += s(14.0);

    surface.draw_text(
        copy.text(
            "Celebrate quota recovery",
            "额度恢复时播放小庆祝",
            "額度恢復時播放小慶祝",
        ),
        mood_card.x + pad,
        cy,
        toggle_x - mood_card.x - pad - s(12.0),
        s(22.0),
        fonts.body_semi,
        theme.fg,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    let t_celeb = draw_toggle_switch(
        surface,
        toggle_x,
        cy,
        vm.celebration_enabled,
        true,
        theme,
        scale,
    );
    layout.push(t_celeb, SettingsHit::RemCelebrationToggle, true);
    surface.draw_text(
        copy.text(
            "A brief animation, independent of reminders.",
            "播放短暂庆祝，与提醒独立。",
            "播放短暫慶祝，與提醒獨立。",
        ),
        mood_card.x + pad,
        cy + s(24.0),
        w - pad * 2,
        s(18.0),
        fonts.small,
        theme.muted,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );

    draw_mood_mascot(
        surface,
        mood_card.x + pad + s(4.0),
        cy + s(48.0),
        s(36.0),
        QuotaMood::Recovered,
        true,
        vm.dark,
    );
    let pc_txt = copy.text("Preview celebration", "预览庆祝", "預覽慶祝");
    let pc_w = (surface.measure_text_width(pc_txt, fonts.btn) + s(32.0)).max(s(108.0));
    let pc_rect = UiRect::new(mood_card.x + pad + s(52.0), cy + s(49.0), pc_w, s(34.0));
    draw_tactile_button(
        surface,
        pc_rect,
        pc_txt,
        fonts.btn,
        TactileButtonVariant::Secondary,
        btn_state(SettingsHit::RemPreviewCelebration, true, hovered, pressed),
        vm.dark,
        scale,
    );
    layout.push(pc_rect, SettingsHit::RemPreviewCelebration, true);

    y += mood_h + s(14.0);

    let sys_txt = copy.text("Notification settings…", "通知设置…", "通知設定…");
    let sys_w = (surface.measure_text_width(sys_txt, fonts.btn) + s(32.0)).max(s(120.0));
    let sys_rect = UiRect::new(x, y, sys_w, s(36.0));
    draw_tactile_button(
        surface,
        sys_rect,
        sys_txt,
        fonts.btn,
        TactileButtonVariant::Secondary,
        btn_state(SettingsHit::RemSystemNotif, true, hovered, pressed),
        vm.dark,
        scale,
    );
    layout.push(sys_rect, SettingsHit::RemSystemNotif, true);
    y + s(48.0)
}

fn paint_mobile_page(
    surface: &mut LayeredSurface,
    vm: &SettingsRenderState,
    copy: &QuotaLocalization,
    theme: &UiTheme,
    fonts: &FontSet,
    x: i32,
    y_start: i32,
    w: i32,
    hovered: SettingsHit,
    pressed: SettingsHit,
    scale: f64,
    layout: &mut SettingsLayout,
) -> i32 {
    let s = |v: f64| -> i32 { (v * scale).round() as i32 };
    let mut y = draw_page_header(
        surface,
        copy.text("Mobile push", "手机推送", "手機推播"),
        copy.text(
            "Receive quota reminders on iPhone through Bark.",
            "通过 Bark 在 iPhone 接收额度提醒。",
            "透過 Bark 在 iPhone 接收額度提醒。",
        ),
        x,
        y_start,
        w,
        theme,
        fonts,
        scale,
    );

    let pad = s(18.0);

    // Card 1: Bark Connection Card.
    let conn_h = s(226.0);
    let conn_card = UiRect::new(x, y, w, conn_h);
    draw_card(surface, conn_card, s(10.0), theme);
    let ix = conn_card.x + pad;
    let iw = w - pad * 2;
    let mut cy = conn_card.y + s(16.0);

    // Red Bark icon + "Bark" + subtitle + right Enable mobile push toggle.
    let badge_sz = s(42.0);
    surface.fill_round_rect(ix, cy, badge_sz, badge_sz, s(10.0), theme.bark_red, 255);
    draw_bark_bell_icon(
        surface,
        ix + s(9.0),
        cy + s(9.0),
        s(24.0),
        RgbColor::new(255, 255, 255),
    );
    surface.draw_text(
        "Bark",
        ix + badge_sz + s(12.0),
        cy + s(2.0),
        s(120.0),
        s(22.0),
        fonts.card_title,
        theme.fg,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    surface.draw_text(
        copy.text(
            "Quota reminders on iPhone",
            "在 iPhone 接收额度提醒",
            "在 iPhone 接收額度提醒",
        ),
        ix + badge_sz + s(12.0),
        cy + s(24.0),
        s(220.0),
        s(18.0),
        fonts.small,
        theme.muted,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );

    let toggle_x = ix + iw - s(38.0);
    let enable_lbl = copy.text("Enable mobile push", "启用手机推送", "啟用手機推播");
    let enable_w = surface.measure_text_width(enable_lbl, fonts.body) + s(12.0);
    surface.draw_text(
        enable_lbl,
        toggle_x - enable_w,
        cy + s(10.0),
        enable_w,
        s(22.0),
        fonts.body,
        theme.fg,
        DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
    );
    let t_bark = draw_toggle_switch(
        surface,
        toggle_x,
        cy + s(10.0),
        vm.bark_enabled,
        vm.bark_has_key,
        theme,
        scale,
    );
    layout.push(t_bark, SettingsHit::BarkToggle, vm.bark_has_key);

    cy += badge_sz + s(10.0);
    surface.draw_text(
        &vm.bark_status_text,
        ix,
        cy,
        iw,
        s(18.0),
        fonts.small,
        theme.muted,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    );
    cy += s(24.0);

    surface.draw_text(
        "Device Key",
        ix,
        cy,
        iw,
        s(20.0),
        fonts.body,
        theme.fg,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    cy += s(24.0);

    // Input box + Eye button.
    let eye_w = s(38.0);
    let input_h = s(34.0);
    let input_w = (iw - eye_w - s(8.0)).max(s(140.0));
    let input_rect = UiRect::new(ix, cy, input_w, input_h);
    surface.fill_round_rect(
        input_rect.x,
        input_rect.y,
        input_rect.w,
        input_rect.h,
        s(6.0),
        theme.input_bg,
        255,
    );
    surface.stroke_round_rect(
        input_rect.x,
        input_rect.y,
        input_rect.w,
        input_rect.h,
        s(6.0),
        theme.input_border,
        220,
    );
    layout.bark_input_rect = Some(UiRect::new(
        input_rect.x + s(8.0),
        input_rect.y + s(7.0),
        (input_rect.w - s(16.0)).max(20),
        (input_rect.h - s(14.0)).max(14),
    ));
    // Paint masked bullets or placeholder directly in the DIB (overlaid by live Win32 EDIT when interactive).
    let (preview_txt, preview_col) = if vm.bark_has_key {
        ("••••••••••••••••••••••••", theme.fg)
    } else {
        (
            copy.text(
                "Paste Device Key (not the full URL)",
                "粘贴 Device Key（不是完整网址）",
                "貼上 Device Key（不是完整網址）",
            ),
            theme.muted,
        )
    };
    surface.draw_text(
        preview_txt,
        input_rect.x + s(10.0),
        input_rect.y,
        (input_rect.w - s(20.0)).max(20),
        input_rect.h,
        fonts.body,
        preview_col,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    );

    let eye_rect = UiRect::new(ix + input_w + s(8.0), cy, eye_w, input_h);
    draw_tactile_button(
        surface,
        eye_rect,
        "",
        fonts.btn,
        TactileButtonVariant::Ghost,
        btn_state(SettingsHit::BarkReveal, true, hovered, pressed),
        vm.dark,
        scale,
    );
    draw_eye_icon(
        surface,
        eye_rect.x + (eye_w - s(18.0)) / 2,
        eye_rect.y + (input_h - s(18.0)) / 2,
        s(18.0),
        theme.muted,
    );
    layout.push(eye_rect, SettingsHit::BarkReveal, true);
    cy += input_h + s(12.0);

    // Save / Clear / Send test push tactile buttons.
    let btn_h = s(36.0);
    let mut bx = ix;
    let save_txt = copy.text("Save key", "保存 Key", "儲存 Key");
    let clear_txt = copy.text("Clear key", "清除 Key", "清除 Key");
    let test_txt = copy.text("Send test push", "发送测试推送", "傳送測試推播");
    for (txt, hit, variant, enabled) in [
        (
            save_txt,
            SettingsHit::BarkSave,
            TactileButtonVariant::Primary,
            !vm.bark_testing,
        ),
        (
            clear_txt,
            SettingsHit::BarkClear,
            TactileButtonVariant::Secondary,
            vm.bark_has_key || vm.bark_enabled,
        ),
        (
            test_txt,
            SettingsHit::BarkTest,
            TactileButtonVariant::Secondary,
            vm.bark_has_key && !vm.bark_testing,
        ),
    ] {
        let bw = (surface.measure_text_width(txt, fonts.btn) + s(32.0)).max(s(98.0));
        let r = UiRect::new(bx, cy, bw, btn_h);
        draw_tactile_button(
            surface,
            r,
            txt,
            fonts.btn,
            variant,
            btn_state(hit, enabled, hovered, pressed),
            vm.dark,
            scale,
        );
        layout.push(r, hit, enabled);
        bx += bw + s(10.0);
    }
    cy += btn_h + s(10.0);

    surface.draw_text(
        copy.text(
            "Official server: https://api.day.app · Key secured in Windows Credential Manager.",
            "官方服务器：https://api.day.app · Key 安全保存在 Windows 凭据管理器。",
            "官方伺服器：https://api.day.app · Key 安全儲存在 Windows 認證管理員。",
        ),
        ix,
        cy,
        iw,
        s(18.0),
        fonts.small,
        theme.muted,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    );
    y += conn_h + s(14.0);

    // Card 2: Connection Guide Card (Step strip + iPhone DEMO diagram + 3 columns).
    let guide_h = s(386.0);
    let guide_card = UiRect::new(x, y, w, guide_h);
    draw_card(surface, guide_card, s(10.0), theme);
    let mut gy = guide_card.y + s(16.0);

    surface.draw_text(
        copy.text("Connection guide", "连接向导", "連線指南"),
        ix,
        gy,
        iw,
        s(24.0),
        fonts.card_title,
        theme.fg,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    gy += s(34.0);

    // Step strip: (1) Install Bark — (2) Get Key — (3) Connect & test.
    let step_titles = [
        copy.text("Install Bark", "安装 Bark", "安裝 Bark"),
        copy.text("Get Key", "获取 Key", "取得 Key"),
        copy.text("Connect & test", "连接测试", "連線測試"),
    ];
    let step_col_w = iw / 3;
    for (i, title) in step_titles.iter().enumerate() {
        let sx = ix + (i as i32) * step_col_w;
        let circle_bg = if i < 2 {
            theme.step_green
        } else if vm.dark {
            RgbColor::new(67, 72, 83)
        } else {
            RgbColor::new(226, 230, 236)
        };
        let circle_fg = if i < 2 || vm.dark {
            RgbColor::new(255, 255, 255)
        } else {
            theme.fg
        };
        let r = 12.0 * scale;
        surface.fill_circle(f64::from(sx) + r, f64::from(gy) + r, r, circle_bg, 255);
        surface.draw_text(
            &(i + 1).to_string(),
            sx,
            gy,
            s(24.0),
            s(24.0),
            fonts.small,
            circle_fg,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        surface.draw_text(
            title,
            sx + s(30.0),
            gy,
            step_col_w - s(46.0),
            s(24.0),
            fonts.muted,
            theme.fg,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );
        if i < 2 {
            surface.draw_hline(
                sx + step_col_w - s(16.0),
                gy + s(12.0),
                s(12.0),
                theme.muted,
                160,
            );
        }
    }
    gy += s(36.0);

    // Diagram banner with BarkPhoneIllustration + highlighted DEMO_KEY URL!
    let diag_h = s(156.0);
    surface.fill_round_rect(ix, gy, iw, diag_h, s(8.0), theme.guide_banner_bg, 255);
    draw_bark_phone_illustration(
        surface,
        ix + s(12.0),
        gy + s(6.0),
        s(110.0),
        s(146.0),
        scale,
    );
    let ux = ix + s(136.0);
    let uw = (iw - s(148.0)).max(s(160.0));
    surface.draw_text(
        copy.text(
            "Illustration · Example only",
            "操作示意 · 仅为示例",
            "操作示意 · 僅為範例",
        ),
        ux,
        gy + s(34.0),
        uw,
        s(18.0),
        fonts.small,
        theme.muted,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    let prefix = "https://api.day.app/";
    let demo_key = "DEMO_KEY";
    let suffix = "/test";
    let pre_w = surface.measure_text_width(prefix, fonts.body);
    let key_w = surface.measure_text_width(demo_key, fonts.body_semi) + s(8.0);
    let url_y = gy + s(62.0);
    surface.draw_text(
        prefix,
        ux,
        url_y,
        pre_w + s(4.0),
        s(24.0),
        fonts.body,
        theme.fg,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    surface.fill_round_rect(
        ux + pre_w,
        url_y + s(2.0),
        key_w,
        s(20.0),
        s(3.0),
        RgbColor::new(255, 203, 220),
        255,
    );
    surface.draw_text(
        demo_key,
        ux + pre_w,
        url_y,
        key_w,
        s(24.0),
        fonts.body_semi,
        RgbColor::new(175, 21, 73),
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );
    surface.draw_text(
        suffix,
        ux + pre_w + key_w + s(2.0),
        url_y,
        s(50.0),
        s(24.0),
        fonts.body,
        theme.fg,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    surface.draw_text(
        copy.text(
            "↑ Copy only this Key segment. Your key will differ.",
            "↑ 只复制这一段 Key，实际内容可能不同。",
            "↑ 只複製這一段 Key，實際內容可能不同。",
        ),
        ux + (pre_w / 2).min(s(80.0)),
        url_y + s(28.0),
        uw - (pre_w / 2).min(s(80.0)),
        s(32.0),
        fonts.small,
        theme.muted,
        DT_LEFT | DT_WORDBREAK,
    );
    gy += diag_h + s(16.0);

    // 3 Step detail columns.
    let col3_w = (iw - s(20.0)) / 3;
    let step_bodies = [
        (
            format!("1  {}", step_titles[0]),
            copy.text(
                "Install Bark from the iPhone App Store and allow notifications.",
                "在 iPhone App Store 安装 Bark，并允许通知。",
                "在 iPhone App Store 安裝 Bark，並允許通知。",
            ),
        ),
        (
            format!("2  {}", copy.text("Get Device Key", "获取 Device Key", "取得 Device Key")),
            copy.text(
                "Open Bark. Copy the first segment after api.day.app/ up to the next /. Do not paste the full URL.",
                "打开 Bark，复制 api.day.app/ 后的第一段（到下一个 / 为止），不要粘贴完整网址。",
                "開啟 Bark，複製 api.day.app/ 後的第一段（到下一個 / 為止），請勿貼上完整網址。",
            ),
        ),
        (
            format!("3  {}", step_titles[2]),
            copy.text(
                "Paste Key → Save → Enable. Send a sample test, then check your phone.",
                "粘贴 Key → 保存 → 开启推送。发送示例测试后检查手机。",
                "貼上 Key → 儲存 → 開啟推播。傳送範例測試後檢查手機。",
            ),
        ),
    ];
    for (i, (hdr, body)) in step_bodies.iter().enumerate() {
        let sx = ix + (i as i32) * (col3_w + s(10.0));
        surface.draw_text(
            hdr,
            sx,
            gy,
            col3_w,
            s(20.0),
            fonts.body_semi,
            theme.fg,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );
        surface.draw_text(
            body,
            sx,
            gy + s(24.0),
            col3_w,
            s(64.0),
            fonts.small,
            theme.muted,
            DT_LEFT | DT_WORDBREAK,
        );
        if i == 0 {
            let gb_txt = copy.text("Get Bark ↗", "获取 Bark ↗", "取得 Bark ↗");
            let gb_w = (surface.measure_text_width(gb_txt, fonts.btn) + s(28.0)).max(s(98.0));
            let r = UiRect::new(sx, gy + s(90.0), gb_w, s(34.0));
            draw_tactile_button(
                surface,
                r,
                gb_txt,
                fonts.btn,
                TactileButtonVariant::Primary,
                btn_state(SettingsHit::BarkGetApp, true, hovered, pressed),
                vm.dark,
                scale,
            );
            layout.push(r, SettingsHit::BarkGetApp, true);
        } else if i == 2 {
            let gt_w = (surface.measure_text_width(test_txt, fonts.btn) + s(28.0)).max(s(108.0));
            let r = UiRect::new(sx, gy + s(90.0), gt_w, s(34.0));
            let en = vm.bark_has_key && !vm.bark_testing;
            draw_tactile_button(
                surface,
                r,
                test_txt,
                fonts.btn,
                TactileButtonVariant::Secondary,
                btn_state(SettingsHit::BarkGuideTest, en, hovered, pressed),
                vm.dark,
                scale,
            );
            layout.push(r, SettingsHit::BarkGuideTest, en);
        }
    }
    y += guide_h + s(12.0);

    let tut_txt = copy.text(
        "Read official tutorial ↗",
        "查看官方教程 ↗",
        "查看官方教學 ↗",
    );
    let tut_w = (surface.measure_text_width(tut_txt, fonts.btn) + s(32.0)).max(s(144.0));
    let tut_rect = UiRect::new(x, y, tut_w, s(36.0));
    draw_tactile_button(
        surface,
        tut_rect,
        tut_txt,
        fonts.btn,
        TactileButtonVariant::Secondary,
        btn_state(SettingsHit::BarkTutorial, true, hovered, pressed),
        vm.dark,
        scale,
    );
    layout.push(tut_rect, SettingsHit::BarkTutorial, true);
    y += s(44.0);

    surface.draw_text(
        copy.text(
            "Mobile push is independent of desktop bubbles. Blank input keeps the saved key.",
            "手机推送独立于桌面气泡。启用后标题和正文经 HTTPS 发送到 Bark 与 APNs；留空保留已保存 Key。",
            "手機推播獨立於桌面氣泡。啟用後標題與內文經 HTTPS 傳送至 Bark 與 APNs；留空保留已儲存 Key。",
        ),
        x,
        y,
        w,
        s(34.0),
        fonts.small,
        theme.muted,
        DT_LEFT | DT_WORDBREAK,
    );
    y + s(40.0)
}

fn paint_about_page(
    surface: &mut LayeredSurface,
    vm: &SettingsRenderState,
    copy: &QuotaLocalization,
    theme: &UiTheme,
    fonts: &FontSet,
    x: i32,
    y_start: i32,
    w: i32,
    hovered: SettingsHit,
    pressed: SettingsHit,
    scale: f64,
    layout: &mut SettingsLayout,
) -> i32 {
    let s = |v: f64| -> i32 { (v * scale).round() as i32 };
    let mut y = draw_page_header(
        surface,
        copy.text("About app", "关于应用", "關於應用"),
        copy.text(
            "Quota status, at a glance.",
            "额度状态，一眼即知。",
            "額度狀態，一眼即知。",
        ),
        x,
        y_start,
        w,
        theme,
        fonts,
        scale,
    );

    let pad = s(18.0);
    let ix = x + pad;
    let iw = w - pad * 2;

    // Card 1: Hero Brand Card (78×78 theme-aware QuotaBar logo + "QuotaBar  1.7.0" + "你的额度小伙伴").
    let hero_h = s(104.0);
    let hero_card = UiRect::new(x, y, w, hero_h);
    draw_card(surface, hero_card, s(10.0), theme);
    let logo_sz = s(74.0);
    if let Some(logo) = assets::quota_icon(vm.dark).or_else(assets::application_logo) {
        surface.blit_rgba(
            logo,
            ix,
            hero_card.y + (hero_h - logo_sz) / 2,
            logo_sz,
            logo_sz,
            true,
            255,
        );
    }
    surface.draw_text(
        &format!("QuotaBar  {}", vm.version_short),
        ix + logo_sz + s(18.0),
        hero_card.y + s(28.0),
        iw - logo_sz - s(18.0),
        s(28.0),
        fonts.hero_title,
        theme.fg,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    surface.draw_text(
        copy.text("Your quota companion", "你的额度小伙伴", "你的額度小夥伴"),
        ix + logo_sz + s(18.0),
        hero_card.y + s(60.0),
        iw - logo_sz - s(18.0),
        s(22.0),
        fonts.body,
        theme.muted,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    y += hero_h + s(12.0);

    // Card 2: Version & Updates.
    let busy = vm.update_phase.is_busy();
    let show_progress = vm.update_checking || busy;
    let has_avail = vm.available_version.is_some();
    let can_cancel = vm.update_phase.can_cancel();

    let mut upd_h = s(156.0);
    if !vm.policy_active {
        upd_h += s(36.0);
    }
    if show_progress {
        upd_h += s(18.0);
    }
    if has_avail {
        upd_h += s(52.0);
    }
    if can_cancel {
        upd_h += s(46.0);
    }
    if !vm.release_notes.is_empty() && has_avail {
        upd_h += s(44.0);
    }

    let upd_card = UiRect::new(x, y, w, upd_h);
    draw_card(surface, upd_card, s(10.0), theme);
    let toggle_x = ix + iw - s(38.0);
    let mut uy = upd_card.y + s(16.0);

    surface.draw_text(
        copy.text("Version & updates", "版本与更新", "版本與更新"),
        ix,
        uy,
        iw,
        s(24.0),
        fonts.card_title,
        theme.fg,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    uy += s(34.0);

    surface.draw_text(
        copy.text(
            "Automatically check for updates",
            "自动检查更新",
            "自動檢查更新",
        ),
        ix,
        uy,
        toggle_x - ix - s(12.0),
        s(26.0),
        fonts.body,
        theme.fg,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    let t_auto = draw_toggle_switch(
        surface,
        toggle_x,
        uy + s(2.0),
        vm.automatic_updates,
        true,
        theme,
        scale,
    );
    layout.push(t_auto, SettingsHit::UpdAutoToggle, true);
    uy += s(36.0);

    if vm.policy_active {
        surface.draw_text(
            copy.text(
                "Choose update notification channels in Reminder settings.",
                "更新提醒渠道请在提醒设置中选择。",
                "更新提醒管道請在提醒設定中選擇。",
            ),
            ix,
            uy,
            iw,
            s(20.0),
            fonts.small,
            theme.muted,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        uy += s(28.0);
    } else {
        surface.draw_text(
            copy.text("Update reminders", "更新提醒", "更新提醒"),
            ix,
            uy,
            toggle_x - ix - s(12.0),
            s(26.0),
            fonts.body,
            theme.fg,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        let t_rem = draw_toggle_switch(
            surface,
            toggle_x,
            uy + s(2.0),
            vm.update_reminders,
            true,
            theme,
            scale,
        );
        layout.push(t_rem, SettingsHit::UpdRemindersToggle, true);
        uy += s(36.0);
    }

    // Status text + Check for updates button.
    let chk_txt = copy.text("Check for updates", "检查更新", "檢查更新");
    let chk_w = (surface.measure_text_width(chk_txt, fonts.btn) + s(34.0)).max(s(106.0));
    let chk_rect = UiRect::new(ix + iw - chk_w, uy + s(2.0), chk_w, s(36.0));
    let chk_enabled = !vm.update_checking && !busy;
    draw_tactile_button(
        surface,
        chk_rect,
        chk_txt,
        fonts.btn,
        TactileButtonVariant::Primary,
        btn_state(SettingsHit::UpdCheck, chk_enabled, hovered, pressed),
        vm.dark,
        scale,
    );
    layout.push(chk_rect, SettingsHit::UpdCheck, chk_enabled);

    surface.draw_text(
        &vm.update_status_text,
        ix,
        uy,
        (chk_rect.x - ix - s(14.0)).max(s(120.0)),
        s(42.0),
        fonts.muted,
        theme.fg,
        DT_LEFT | DT_WORDBREAK,
    );
    uy += s(46.0);

    if show_progress {
        let bar_h = s(4.0).max(3);
        surface.fill_round_rect(ix, uy, iw, bar_h, s(2.0), theme.track, 255);
        let fill_pct = if vm.update_phase == UpdateOperationPhase::Downloading {
            vm.update_percent.min(100)
        } else {
            38
        };
        let fill_w = (f64::from(iw) * f64::from(fill_pct) / 100.0).round() as i32;
        if fill_w > 0 {
            surface.fill_round_rect(ix, uy, fill_w, bar_h, s(2.0), theme.toggle_on, 255);
        }
        uy += s(16.0);
    }

    if has_avail {
        let btn_h = s(36.0);
        let mut bx = ix;
        let inst_txt = if vm.update_phase == UpdateOperationPhase::Failed {
            copy.text("Retry update", "重试更新", "重試更新")
        } else {
            copy.text("Update now", "立即更新", "立即更新")
        };
        let notes_txt = copy.text("View release notes", "查看更新内容", "查看更新內容");
        let later_txt = copy.text("Remind later", "稍后提醒", "稍後提醒");
        let skip_txt = copy.text("Skip version", "跳过此版本", "跳過此版本");
        for (txt, hit, variant) in [
            (
                inst_txt,
                SettingsHit::UpdInstall,
                TactileButtonVariant::Primary,
            ),
            (notes_txt, SettingsHit::UpdNotes, TactileButtonVariant::Text),
            (
                later_txt,
                SettingsHit::UpdSnooze,
                TactileButtonVariant::Secondary,
            ),
            (
                skip_txt,
                SettingsHit::UpdSkip,
                TactileButtonVariant::Tertiary,
            ),
        ] {
            let bw = (surface.measure_text_width(txt, fonts.btn) + s(32.0)).max(s(92.0));
            let r = UiRect::new(bx, uy, bw, btn_h);
            draw_tactile_button(
                surface,
                r,
                txt,
                fonts.btn,
                variant,
                btn_state(hit, !busy, hovered, pressed),
                vm.dark,
                scale,
            );
            layout.push(r, hit, !busy);
            bx += bw + s(10.0);
        }
        uy += btn_h + s(10.0);
    }

    if can_cancel {
        let cancel_txt = copy.text("Cancel download", "取消下载", "取消下載");
        let cancel_w = (surface.measure_text_width(cancel_txt, fonts.btn) + s(34.0)).max(s(108.0));
        let cancel_rect = UiRect::new(ix, uy, cancel_w, s(36.0));
        draw_tactile_button(
            surface,
            cancel_rect,
            cancel_txt,
            fonts.btn,
            TactileButtonVariant::Primary,
            btn_state(SettingsHit::UpdCancel, true, hovered, pressed),
            vm.dark,
            scale,
        );
        layout.push(cancel_rect, SettingsHit::UpdCancel, true);
        uy += s(44.0);
    }

    if !vm.release_notes.is_empty() && has_avail {
        surface.draw_text(
            &vm.release_notes,
            ix,
            uy,
            iw,
            s(40.0),
            fonts.small,
            theme.muted,
            DT_LEFT | DT_WORDBREAK | DT_END_ELLIPSIS,
        );
    }
    y += upd_h + s(12.0);

    // Card 3: Blue-tinted Beta Experience Card with Shield icon.
    let beta_h = s(96.0);
    let beta_card = UiRect::new(x, y, w, beta_h);
    surface.fill_round_rect(
        beta_card.x,
        beta_card.y,
        beta_card.w,
        beta_card.h,
        s(10.0),
        theme.beta_card_bg,
        255,
    );
    surface.stroke_round_rect(
        beta_card.x,
        beta_card.y,
        beta_card.w,
        beta_card.h,
        s(10.0),
        theme.beta_card_border,
        255,
    );
    let by = beta_card.y + s(14.0);
    draw_shield_icon(
        surface,
        ix,
        by + s(3.0),
        s(18.0),
        RgbColor::new(30, 144, 255),
    );
    surface.draw_text(
        copy.text("Beta experience", "内测体验", "內測體驗"),
        ix + s(26.0),
        by,
        toggle_x - ix - s(36.0),
        s(24.0),
        fonts.body_semi,
        theme.fg,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    let t_beta = draw_toggle_switch(
        surface,
        toggle_x,
        by + s(1.0),
        vm.beta_enabled,
        !vm.beta_busy,
        theme,
        scale,
    );
    layout.push(t_beta, SettingsHit::UpdBetaToggle, !vm.beta_busy);
    surface.draw_text(
        copy.text(
            "Beta releases may be unstable. Installation requires your confirmation.",
            "内测版本可能不稳定，安装需手动确认。",
            "內測版本可能不穩定，安裝需手動確認。",
        ),
        ix,
        by + s(30.0),
        iw,
        s(20.0),
        fonts.muted,
        theme.muted,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    );
    surface.draw_text(
        &vm.beta_state_text,
        ix,
        by + s(54.0),
        iw,
        s(18.0),
        fonts.small,
        theme.muted,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    );
    y += beta_h + s(12.0);

    // Card 4: Related Links (GitHub, Report an issue, Official website in clean 3-column grid).
    let links_h = s(126.0);
    let links_card = UiRect::new(x, y, w, links_h);
    draw_card(surface, links_card, s(10.0), theme);
    let mut ly = links_card.y + s(14.0);
    surface.draw_text(
        copy.text("Related links", "相关链接", "相關連結"),
        ix,
        ly,
        iw,
        s(24.0),
        fonts.card_title,
        theme.fg,
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    ly += s(34.0);

    let links = [
        (
            "GitHub  ↗",
            product_links::REPOSITORY_DISPLAY,
            SettingsHit::LinkGitHub,
        ),
        (
            copy.text("Report an issue  ↗", "问题反馈  ↗", "問題回報  ↗"),
            copy.text(
                "Share suggestions and problems",
                "欢迎提出建议与问题",
                "歡迎提出建議與問題",
            ),
            SettingsHit::LinkFeedback,
        ),
        (
            copy.text("Official website  ↗", "官方网站  ↗", "官方網站  ↗"),
            product_links::OFFICIAL_WEBSITE_DISPLAY,
            SettingsHit::LinkWebsite,
        ),
    ];
    let col_gap = s(12.0);
    let col_w = ((iw - col_gap * 2) / 3).max(1);
    for (idx, (title, sub, hit)) in links.into_iter().enumerate() {
        let lx = ix + (idx as i32) * (col_w + col_gap);
        let bw = clamped_span(
            surface.measure_text_width(title, fonts.btn) + s(28.0),
            s(108.0),
            col_w,
        );
        let r = UiRect::new(lx, ly, bw, s(34.0));
        draw_tactile_button(
            surface,
            r,
            title,
            fonts.btn,
            TactileButtonVariant::Primary,
            btn_state(hit, true, hovered, pressed),
            vm.dark,
            scale,
        );
        layout.push(r, hit, true);
        surface.draw_text(
            sub,
            lx + s(2.0),
            ly + s(38.0),
            (col_w - s(4.0)).max(1),
            s(20.0),
            fonts.small,
            theme.muted,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );
    }
    y += links_h + s(14.0);

    surface.draw_text(
        copy.text(
            "Runs independently · Account and settings stored locally",
            "独立运行 · 账户与设置保存在本机",
            "獨立運作 · 帳號與設定儲存在本機",
        ),
        x,
        y,
        w,
        s(22.0),
        fonts.muted,
        theme.muted,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
    );
    y + s(30.0)
}

fn sync_child_edits(hwnd: HWND, st: &mut SettingsWindowState) {
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: Querying client bounds of our owned Settings window.
    let _ = unsafe { GetClientRect(hwnd, &raw mut rc) };
    let h = (rc.bottom - rc.top).max(1);

    if !st.hwnd_bark_edit.is_null() {
        if let Some(r) = st.layout.bark_input_rect
            && r.y >= 0
            && r.y + r.h <= h
        {
            // SAFETY: Positioning Bark EDIT overlay inside its painted rounded input frame.
            unsafe { MoveWindow(st.hwnd_bark_edit, r.x, r.y, r.w, r.h, 1) };
            // SAFETY: Showing Bark EDIT overlay on Page 4.
            unsafe { ShowWindow(st.hwnd_bark_edit, SW_SHOW) };
        } else {
            // SAFETY: Hiding Bark EDIT overlay when scrolled out or on other pages.
            unsafe { ShowWindow(st.hwnd_bark_edit, SW_HIDE) };
        }
    }

    if !st.hwnd_threshold_edit.is_null() {
        if let Some(r) = st.layout.inline_add_rect
            && r.y >= 0
            && r.y + r.h <= h
        {
            // SAFETY: Positioning inline threshold EDIT overlay inside its painted chip frame.
            unsafe {
                MoveWindow(
                    st.hwnd_threshold_edit,
                    r.x + 4,
                    r.y + 4,
                    (r.w - 8).max(16),
                    (r.h - 8).max(14),
                    1,
                )
            };
            // SAFETY: Showing inline threshold EDIT overlay.
            unsafe { ShowWindow(st.hwnd_threshold_edit, SW_SHOW) };
        } else {
            // SAFETY: Hiding inline threshold EDIT overlay.
            unsafe { ShowWindow(st.hwnd_threshold_edit, SW_HIDE) };
        }
    }
}

fn read_edit_text(hwnd: HWND) -> String {
    if hwnd.is_null() {
        return String::new();
    }
    // SAFETY: Querying text length of owned child EDIT control.
    let len = unsafe { GetWindowTextLengthW(hwnd) };
    if len <= 0 {
        return String::new();
    }
    let mut buf = vec![0_u16; usize::try_from(len).unwrap_or(0) + 1];
    // SAFETY: Reading UTF-16 text into sized buffer from owned child EDIT control.
    let _ = unsafe {
        GetWindowTextW(
            hwnd,
            buf.as_mut_ptr(),
            i32::try_from(buf.len()).unwrap_or(0),
        )
    };
    from_wide_slice(&buf)
}

fn show_choice_popup(hwnd: HWND, anchor: UiRect, items: &[&str], selected: usize) -> Option<usize> {
    // SAFETY: Creating a transient Win32 popup menu for styled dropdown selection.
    let menu = unsafe { CreatePopupMenu() };
    if menu.is_null() {
        return None;
    }
    for (idx, label) in items.iter().enumerate() {
        let wide = to_wide(label);
        let flags = MF_STRING
            | if idx == selected {
                MF_CHECKED
            } else {
                MF_UNCHECKED
            };
        // SAFETY: Appending localized menu item to owned popup menu.
        let _ = unsafe { AppendMenuW(menu, flags, idx + 1, wide.as_ptr()) };
    }
    let mut pt = POINT {
        x: anchor.x,
        y: anchor.y + anchor.h,
    };
    // SAFETY: Converting client coordinates to screen coordinates for popup menu placement.
    let _ = unsafe { ClientToScreen(hwnd, &raw mut pt) };
    // SAFETY: Displaying modal popup menu and returning chosen item ID.
    let cmd = unsafe {
        TrackPopupMenuEx(
            menu,
            TPM_LEFTALIGN | TPM_TOPALIGN | TPM_RETURNCMD,
            pt.x,
            pt.y,
            hwnd,
            null(),
        )
    };
    // SAFETY: Destroying transient popup menu handle.
    unsafe { DestroyMenu(menu) };
    if cmd > 0 {
        usize::try_from(cmd - 1).ok()
    } else {
        None
    }
}

fn commit_inline_threshold(st: &mut SettingsWindowState) {
    let Some(kind) = st.inline_add.take() else {
        return;
    };
    let raw = read_edit_text(st.hwnd_threshold_edit);
    let trimmed = raw.trim();
    if let Ok(val) = trimmed.parse::<i32>() {
        let max_val = match kind {
            InlineAddKind::Low => 99,
            InlineAddKind::Bank => 8760,
        };
        if (1..=max_val).contains(&val) {
            let mut next = match kind {
                InlineAddKind::Low => st.policy.configured_low_thresholds(),
                InlineAddKind::Bank => st.policy.configured_bank_hours(),
            };
            if !next.contains(&val) && next.len() < 32 {
                next.push(val);
                next.sort_unstable_by(|a, b| b.cmp(a));
                let cmd = match kind {
                    InlineAddKind::Low => AppCommand::SetLowThresholds(next),
                    InlineAddKind::Bank => AppCommand::SetBankHours(next),
                };
                let _ = st.tx.send(cmd);
            }
        }
    }
    let empty = to_wide("");
    // SAFETY: Clearing inline threshold EDIT after commit.
    unsafe { SetWindowTextW(st.hwnd_threshold_edit, empty.as_ptr()) };
}

fn update_slider_from_x(st: &SettingsWindowState, x: i32) {
    let track = st.layout.slider_track;
    if track.w <= 0 {
        return;
    }
    let pct = ((f64::from(x - track.x) / f64::from(track.w)).clamp(0.0, 1.0) * 100.0).round();
    let _ = st.tx.send(AppCommand::SetFloatingTransparency(pct));
}

fn confirm_beta_two_step(hwnd: HWND, copy: &QuotaLocalization) -> (bool, bool) {
    let t1 = to_wide(copy.text(
        "Enable beta experience (1 / 2)",
        "开启内测体验（1 / 2）",
        "開啟內測體驗（1 / 2）",
    ));
    let m1 = to_wide(copy.text(
        "Beta releases may be unstable and contain unfinished changes. Continue?",
        "内测版本可能不稳定，并包含尚未完成的改动。是否继续？",
        "內測版本可能不穩定，並包含尚未完成的變更。是否繼續？",
    ));
    // SAFETY: Showing step 1 modal confirmation dialog owned by Settings window.
    let c1 = unsafe {
        MessageBoxW(
            hwnd,
            m1.as_ptr(),
            t1.as_ptr(),
            MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
        )
    } == IDYES;
    if !c1 {
        return (false, false);
    }
    let t2 = to_wide(copy.text(
        "Confirm beta experience (2 / 2)",
        "确认开启内测体验（2 / 2）",
        "確認開啟內測體驗（2 / 2）",
    ));
    let m2 = to_wide(copy.text(
        "You may receive beta updates. Installation still requires your action. Enable?",
        "开启后可收到内测更新，安装仍需手动操作。确认开启？",
        "開啟後可收到內測更新，安裝仍需手動操作。確認開啟？",
    ));
    // SAFETY: Showing step 2 modal confirmation dialog owned by Settings window.
    let c2 = unsafe {
        MessageBoxW(
            hwnd,
            m2.as_ptr(),
            t2.as_ptr(),
            MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
        )
    } == IDYES;
    (true, c2)
}

unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: Reading `GWLP_USERDATA` stored by `SettingsWindow::new`.
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut SettingsWindowState;
    if ptr.is_null() {
        // SAFETY: Forwarding messages prior to state attachment.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    // SAFETY: `ptr` remains valid while `SettingsWindow` is alive on the UI thread.
    let st = unsafe { &mut *ptr };

    match msg {
        WM_ERASEBKGND => 1,
        WM_CTLCOLOREDIT => {
            let hdc = wparam as HDC;
            // SAFETY: Styling child EDIT text foreground color to match dark/light theme.
            unsafe { SetTextColor(hdc, st.edit_fg_color.to_colorref()) };
            // SAFETY: Styling child EDIT text background color to match dark/light theme.
            unsafe { SetBkColor(hdc, st.edit_bg_color.to_colorref()) };
            st.edit_bg_brush as LRESULT
        }
        WM_PAINT => {
            // SAFETY: `PAINTSTRUCT` is a plain POD struct valid when zeroed.
            let mut ps: PAINTSTRUCT = unsafe { zeroed() };
            // SAFETY: Beginning paint on our owned Settings window.
            let hdc = unsafe { BeginPaint(hwnd, &raw mut ps) };
            let mut rc = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            // SAFETY: Querying client dimensions of our owned Settings window.
            let _ = unsafe { GetClientRect(hwnd, &raw mut rc) };
            let w = (rc.right - rc.left).max(1);
            let h = (rc.bottom - rc.top).max(1);
            let scale = dpi_scale_for_window(hwnd);
            if let Some(vm) = st.vm.clone()
                && let Some(mut surface) = LayeredSurface::new(w, h)
            {
                let layout = paint_settings_surface(
                    &mut surface,
                    &vm,
                    &st.policy,
                    st.scroll_y,
                    st.hovered,
                    st.pressed,
                    st.troubleshoot_expanded,
                    st.inline_add,
                    scale,
                );
                st.scroll_y = st.scroll_y.clamp(0, layout.max_scroll);
                st.layout = layout;
                surface.blit_to_hdc(hdc, 0, 0);
                sync_child_edits(hwnd, st);
            }
            // SAFETY: Ending paint on our owned Settings window.
            unsafe { EndPaint(hwnd, &raw const ps) };
            0
        }
        WM_SIZE => {
            // SAFETY: Invalidating client area on window resize.
            unsafe { InvalidateRect(hwnd, null(), 0) };
            0
        }
        WM_SETCURSOR => {
            if st.hovered != SettingsHit::None {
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
            if !st.tracking_leave {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: u32::try_from(size_of::<TRACKMOUSEEVENT>()).unwrap_or(0),
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                // SAFETY: Tracking mouse leave for hover reset.
                let _ = unsafe { TrackMouseEvent(&raw mut tme) };
                st.tracking_leave = true;
            }
            let x = i32::from((lparam & 0xFFFF) as i16);
            let y = i32::from(((lparam >> 16) & 0xFFFF) as i16);
            if st.dragging_slider {
                update_slider_from_x(st, x);
                return 0;
            }
            let next_hover = st.layout.hit_test(x, y);
            if next_hover != st.hovered {
                st.hovered = next_hover;
                // SAFETY: Repainting hover state change.
                unsafe { InvalidateRect(hwnd, null(), 0) };
            }
            0
        }
        WM_MOUSELEAVE => {
            st.tracking_leave = false;
            st.hovered = SettingsHit::None;
            st.pressed = SettingsHit::None;
            // SAFETY: Repainting after pointer leaves window.
            unsafe { InvalidateRect(hwnd, null(), 0) };
            0
        }
        WM_LBUTTONDOWN => {
            let x = i32::from((lparam & 0xFFFF) as i16);
            let y = i32::from(((lparam >> 16) & 0xFFFF) as i16);
            let hit = st.layout.hit_test(x, y);
            if st.inline_add.is_some() {
                commit_inline_threshold(st);
            }
            if hit == SettingsHit::DispTransparencySlider {
                st.dragging_slider = true;
                // SAFETY: Capturing pointer while dragging transparency slider.
                unsafe { SetCapture(hwnd) };
                update_slider_from_x(st, x);
                return 0;
            }
            st.pressed = hit;
            if hit != SettingsHit::None {
                // SAFETY: Repainting pressed button state.
                unsafe { InvalidateRect(hwnd, null(), 0) };
            }
            0
        }
        WM_LBUTTONUP => {
            if st.dragging_slider {
                st.dragging_slider = false;
                // SAFETY: Releasing pointer capture after slider drag.
                unsafe { ReleaseCapture() };
                return 0;
            }
            let x = i32::from((lparam & 0xFFFF) as i16);
            let y = i32::from(((lparam >> 16) & 0xFFFF) as i16);
            let target = st.layout.hit_test(x, y);
            let was_pressed = st.pressed;
            st.pressed = SettingsHit::None;
            if target == was_pressed && target != SettingsHit::None {
                handle_settings_click(hwnd, st, target);
            }
            // SAFETY: Repainting after button/toggle activation.
            unsafe { InvalidateRect(hwnd, null(), 0) };
            0
        }
        WM_MOUSEWHEEL => {
            let delta = i32::from(((wparam >> 16) & 0xFFFF) as i16);
            let step = (48.0 * dpi_scale_for_window(hwnd)).round() as i32;
            let next = if delta > 0 {
                st.scroll_y.saturating_sub(step)
            } else {
                st.scroll_y.saturating_add(step)
            }
            .clamp(0, st.layout.max_scroll);
            if next != st.scroll_y {
                st.scroll_y = next;
                // SAFETY: Repainting scrolled settings page.
                unsafe { InvalidateRect(hwnd, null(), 0) };
            }
            0
        }
        WM_COMMAND => {
            let ctl_id = (wparam & 0xFFFF) as isize;
            let notify = u32::try_from((wparam >> 16) & 0xFFFF).unwrap_or(0);
            if ctl_id == ID_BARK_EDIT
                && notify == EN_CHANGE
                && !st.syncing_edit
                && !st.bark_saved_reveal
            {
                st.bark_draft = read_edit_text(st.hwnd_bark_edit);
            } else if ctl_id == ID_THRESHOLD_EDIT && notify == EN_KILLFOCUS {
                commit_inline_threshold(st);
                // SAFETY: Repainting after inline threshold commit.
                unsafe { InvalidateRect(hwnd, null(), 0) };
            }
            0
        }
        WM_CLOSE => {
            hide_bark_secret(st);
            // SAFETY: Hiding Settings window instead of destroying on close button.
            unsafe { ShowWindow(hwnd, SW_HIDE) };
            0
        }
        _ => {
            // SAFETY: Forwarding unhandled messages to default Win32 procedure.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}

fn handle_settings_click(hwnd: HWND, st: &mut SettingsWindowState, hit: SettingsHit) {
    let Some(vm) = st.vm.clone() else {
        return;
    };
    let copy = QuotaLocalization::new(vm.language);
    match hit {
        SettingsHit::None | SettingsHit::DispTransparencySlider => {}
        SettingsHit::Nav(idx) => {
            if let Some(&page) = SettingsPage::ALL.get(idx) {
                let _ = st.tx.send(AppCommand::SelectSettingsPage(page));
            }
        }
        SettingsHit::AccLogin => {
            let _ = st.tx.send(AppCommand::Login);
        }
        SettingsHit::AccCancel => {
            let _ = st.tx.send(AppCommand::CancelLogin);
        }
        SettingsHit::AccRefresh => {
            let _ = st.tx.send(AppCommand::Refresh);
        }
        SettingsHit::AccDetails => {
            let work =
                crate::win32::platform::work_area_for_point(quotabar_model::Point::new(0.0, 0.0));
            let _ = st.tx.send(AppCommand::ToggleSettingsDetail(
                quotabar_model::Point::new(work.x + work.width - 12.0, work.y + work.height - 12.0),
            ));
        }
        SettingsHit::AccLogout => {
            let _ = st.tx.send(AppCommand::Logout);
        }
        SettingsHit::AccTroubleshootToggle => {
            st.troubleshoot_expanded = !st.troubleshoot_expanded;
        }
        SettingsHit::AccReload => {
            let _ = st.tx.send(AppCommand::ReloadRuntime);
        }
        SettingsHit::DispThemeDropdown => {
            if let Some(item) = st.layout.hits.iter().find(|h| h.hit == hit) {
                let choices = [
                    copy.text("System theme", "跟随系统主题", "跟隨系統主題"),
                    copy.text("Light", "浅色", "淺色"),
                    copy.text("Dark", "深色", "深色"),
                ];
                let keys = ["system", "light", "dark"];
                let sel = keys.iter().position(|&k| k == vm.theme_pref).unwrap_or(0);
                if let Some(chosen) = show_choice_popup(hwnd, item.rect, &choices, sel) {
                    let _ = st.tx.send(AppCommand::SetTheme(keys[chosen].to_owned()));
                }
            }
        }
        SettingsHit::DispLangDropdown => {
            if let Some(item) = st.layout.hits.iter().find(|h| h.hit == hit) {
                let choices = [
                    copy.text("System language", "跟随系统语言", "跟隨系統語言"),
                    "简体中文",
                    "繁體中文",
                    "English",
                ];
                let keys = ["system", "zh-CN", "zh-TW", "en"];
                let sel = keys
                    .iter()
                    .position(|&k| k == vm.language_pref)
                    .unwrap_or(0);
                if let Some(chosen) = show_choice_popup(hwnd, item.rect, &choices, sel) {
                    let _ = st.tx.send(AppCommand::SetLanguage(keys[chosen].to_owned()));
                }
            }
        }
        SettingsHit::DispFloatingToggle => {
            let _ = st
                .tx
                .send(AppCommand::SetFloatingEnabled(!vm.floating_enabled));
        }
        SettingsHit::DispTrayQuotaToggle => {
            let _ = st
                .tx
                .send(AppCommand::SetShowQuotaInTray(!vm.show_quota_in_tray));
        }
        SettingsHit::DispStartupToggle => {
            let _ = st
                .tx
                .send(AppCommand::SetLaunchAtLogin(!vm.launch_at_login));
        }
        SettingsHit::RemMaster(idx) => {
            if let Some(&ch) = ALL_CHANNELS.get(idx) {
                let next = !vm.enabled_channels.contains(&ch);
                let _ = st.tx.send(AppCommand::SetNotificationChannel {
                    channel: ch,
                    enabled: next,
                });
            }
        }
        SettingsHit::RemColAll(idx) => {
            if let Some(&ch) = ALL_CHANNELS.get(idx) {
                let _ = st.tx.send(AppCommand::ToggleNotificationColumn(ch));
            }
        }
        SettingsHit::RemCell(ri, ci) => {
            if let (Some(&cat), Some(&ch)) = (MATRIX_CATEGORIES.get(ri), ALL_CHANNELS.get(ci)) {
                let _ = st.tx.send(AppCommand::ToggleNotificationRule {
                    category: cat,
                    channel: ch,
                });
            }
        }
        SettingsHit::RemRemoveLow(val) => {
            let next: Vec<i32> = vm
                .low_thresholds
                .iter()
                .copied()
                .filter(|&v| v != val)
                .collect();
            let _ = st.tx.send(AppCommand::SetLowThresholds(next));
        }
        SettingsHit::RemAddLow => {
            st.inline_add = Some(InlineAddKind::Low);
            let empty = to_wide("");
            // SAFETY: Clearing inline threshold EDIT before focusing.
            unsafe { SetWindowTextW(st.hwnd_threshold_edit, empty.as_ptr()) };
            // SAFETY: Focusing inline threshold EDIT so user can type immediately.
            unsafe { SetFocus(st.hwnd_threshold_edit) };
        }
        SettingsHit::RemRemoveBank(val) => {
            let next: Vec<i32> = vm
                .bank_hours
                .iter()
                .copied()
                .filter(|&v| v != val)
                .collect();
            let _ = st.tx.send(AppCommand::SetBankHours(next));
        }
        SettingsHit::RemAddBank => {
            st.inline_add = Some(InlineAddKind::Bank);
            let empty = to_wide("");
            // SAFETY: Clearing inline threshold EDIT before focusing.
            unsafe { SetWindowTextW(st.hwnd_threshold_edit, empty.as_ptr()) };
            // SAFETY: Focusing inline threshold EDIT so user can type immediately.
            unsafe { SetFocus(st.hwnd_threshold_edit) };
        }
        SettingsHit::RemTest => {
            let _ = st.tx.send(AppCommand::SendTestNotification);
        }
        SettingsHit::RemPause => {
            let _ = st.tx.send(AppCommand::ToggleBubblePause);
        }
        SettingsHit::RemPreviewBubble => {
            let _ = st.tx.send(AppCommand::PreviewBubble);
        }
        SettingsHit::RemOpenMessages => {
            let _ = st.tx.send(AppCommand::OpenMessages);
        }
        SettingsHit::RemEnableFloating => {
            let _ = st.tx.send(AppCommand::SetFloatingEnabled(true));
        }
        SettingsHit::RemRetryPolicy => {
            let _ = st.tx.send(AppCommand::RetryNotificationPolicy);
        }
        SettingsHit::RemMoodsToggle => {
            let _ = st.tx.send(AppCommand::SetMoodsEnabled(!vm.moods_enabled));
        }
        SettingsHit::RemCelebrationToggle => {
            let _ = st
                .tx
                .send(AppCommand::SetCelebrationEnabled(!vm.celebration_enabled));
        }
        SettingsHit::RemPreviewCelebration => {
            let _ = st.tx.send(AppCommand::PreviewCelebration);
        }
        SettingsHit::RemSystemNotif => {
            let _ = st.tx.send(AppCommand::OpenSystemNotificationSettings);
        }
        SettingsHit::BarkToggle => {
            let _ = st.tx.send(AppCommand::SetNotificationChannel {
                channel: NotificationChannel::Mobile,
                enabled: !vm.bark_enabled,
            });
        }
        SettingsHit::BarkReveal => {
            if st.bark_revealed {
                hide_bark_secret(st);
            } else {
                let mut key = st.bark_draft.clone();
                let mut from_saved = false;
                if key.trim().is_empty()
                    && let Some(secret) = (st.reveal_key_callback)()
                {
                    key = secret;
                    from_saved = true;
                }
                if !key.is_empty() && !st.hwnd_bark_edit.is_null() {
                    st.bark_revealed = true;
                    st.bark_saved_reveal = from_saved;
                    st.syncing_edit = true;
                    // SAFETY: Clearing password mask to reveal Device Key explicitly.
                    unsafe { SendMessageW(st.hwnd_bark_edit, EM_SETPASSWORDCHAR, 0, 0) };
                    let wide = to_wide(&key);
                    // SAFETY: Setting revealed Device Key text into EDIT control.
                    unsafe { SetWindowTextW(st.hwnd_bark_edit, wide.as_ptr()) };
                    st.syncing_edit = false;
                }
            }
        }
        SettingsHit::BarkSave => {
            if !st.bark_saved_reveal {
                let key = read_edit_text(st.hwnd_bark_edit);
                if !key.trim().is_empty() {
                    let _ = st.tx.send(AppCommand::SaveBarkKey(key));
                    st.bark_draft.clear();
                    hide_bark_secret(st);
                }
            }
        }
        SettingsHit::BarkClear => {
            st.bark_draft.clear();
            hide_bark_secret(st);
            let _ = st.tx.send(AppCommand::ClearBarkKey);
        }
        SettingsHit::BarkTest | SettingsHit::BarkGuideTest => {
            let _ = st.tx.send(AppCommand::SendBarkTestPush);
        }
        SettingsHit::BarkGetApp => {
            let _ = st
                .tx
                .send(AppCommand::OpenExternalUrl(BARK_APP_STORE_URL.to_owned()));
        }
        SettingsHit::BarkTutorial => {
            let _ = st
                .tx
                .send(AppCommand::OpenExternalUrl(BARK_TUTORIAL_URL.to_owned()));
        }
        SettingsHit::UpdAutoToggle => {
            let _ = st
                .tx
                .send(AppCommand::SetAutomaticUpdates(!vm.automatic_updates));
        }
        SettingsHit::UpdRemindersToggle => {
            let _ = st
                .tx
                .send(AppCommand::SetUpdateReminders(!vm.update_reminders));
        }
        SettingsHit::UpdCheck => {
            let _ = st.tx.send(AppCommand::CheckForUpdates);
        }
        SettingsHit::UpdInstall => {
            let _ = st.tx.send(AppCommand::InstallUpdate);
        }
        SettingsHit::UpdNotes => {
            let _ = st.tx.send(AppCommand::OpenReleaseNotes);
        }
        SettingsHit::UpdSnooze => {
            let _ = st.tx.send(AppCommand::SnoozeUpdate);
        }
        SettingsHit::UpdSkip => {
            let _ = st.tx.send(AppCommand::SkipUpdate);
        }
        SettingsHit::UpdCancel => {
            let _ = st.tx.send(AppCommand::CancelUpdate);
        }
        SettingsHit::UpdBetaToggle => {
            if vm.beta_enabled {
                let _ = st.tx.send(AppCommand::SetBetaEnabled {
                    enabled: false,
                    confirmed_step1: false,
                    confirmed_step2: false,
                });
            } else {
                let (c1, c2) = confirm_beta_two_step(hwnd, &copy);
                let _ = st.tx.send(AppCommand::SetBetaEnabled {
                    enabled: true,
                    confirmed_step1: c1,
                    confirmed_step2: c2,
                });
            }
        }
        SettingsHit::LinkGitHub => {
            let _ = st.tx.send(AppCommand::OpenExternalUrl(
                product_links::REPOSITORY.to_owned(),
            ));
        }
        SettingsHit::LinkFeedback => {
            let _ = st.tx.send(AppCommand::OpenExternalUrl(
                product_links::ISSUES.to_owned(),
            ));
        }
        SettingsHit::LinkWebsite => {
            let _ = st.tx.send(AppCommand::OpenExternalUrl(
                product_links::OFFICIAL_WEBSITE.to_owned(),
            ));
        }
    }
}

const _: u32 = ES_READONLY as u32;
const _: CodexDisplayLanguage = CodexDisplayLanguage::English;
const _: u32 = WS_VISIBLE;
