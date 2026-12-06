//! Native Win32 5-page Settings window covering:
//! 1. Account (identity, status, quota overview, Sign in / Cancel / Refresh / Details / Sign out / Reload)
//! 2. Display (theme, language, floating bar toggle & transparency slider, tray quota, launch at login)
//! 3. Reminders (3 channel masters, 5x3 category×channel matrix, dynamic low % & Bank hours, test, pause, preview, moods & celebration)
//! 4. Mobile push (Bark enable toggle, Credential Manager Device Key input + Show/Hide, Save/Clear/Test, guide & links)
//! 5. About app (version, auto-update, update check/install/cancel/snooze/skip/notes, 2-step Beta consent, GitHub/Issues/Official website links)

use std::mem::{size_of, zeroed};
use std::ptr::null_mut;
use std::sync::mpsc;

use quotabar_model::{QuotaLocalization, product_links};
use quotabar_policy::{NotificationCategory, NotificationChannel, NotificationPolicyPreferences};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{CreateSolidBrush, DeleteObject, HBRUSH, HFONT};
use windows_sys::Win32::UI::Controls::{
    BST_CHECKED, BST_UNCHECKED, EM_SETPASSWORDCHAR, PBM_SETPOS, PBM_SETRANGE, TBM_SETPOS,
    TBM_SETRANGE,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    BM_GETCHECK, BM_SETCHECK, BS_AUTOCHECKBOX, BS_PUSHBUTTON, CB_ADDSTRING, CB_GETCURSEL,
    CB_RESETCONTENT, CB_SETCURSEL, CBN_SELCHANGE, CBS_DROPDOWNLIST, CreateWindowExW,
    DefWindowProcW, DestroyWindow, ES_AUTOHSCROLL, ES_MULTILINE, ES_PASSWORD, ES_READONLY,
    GWLP_USERDATA, GetWindowLongPtrW, GetWindowTextLengthW, GetWindowTextW, IDC_ARROW, IDYES,
    LoadCursorW, MB_DEFBUTTON2, MB_ICONWARNING, MB_YESNO, MessageBoxW, RegisterClassExW, SW_HIDE,
    SW_SHOW, SendMessageW, SetForegroundWindow, SetWindowLongPtrW, SetWindowTextW, ShowWindow,
    WM_CLOSE, WM_COMMAND, WM_HSCROLL, WM_SETFONT, WNDCLASSEXW, WS_BORDER, WS_CHILD,
    WS_EX_CLIENTEDGE, WS_OVERLAPPEDWINDOW, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};

use crate::view_model::{AppCommand, SettingsPage, SettingsRenderState};
use crate::win32::platform::{
    apply_dark_titlebar, create_ui_font, current_hinstance, from_wide_slice, load_app_icon, to_wide,
};

const SETTINGS_CLASS: &str = "QuotaBarSettingsWindow";

const BARK_APP_STORE_URL: &str =
    "https://apps.apple.com/app/bark-custom-notifications/id1403753865";
const BARK_TUTORIAL_URL: &str = "https://bark.day.app/#/tutorial";

// Control IDs
const ID_NAV_BASE: isize = 3000; // 3000..3004 for 5 pages

// Page 1: Account
const ID_ACC_LOGIN: isize = 3101;
const ID_ACC_CANCEL: isize = 3102;
const ID_ACC_REFRESH: isize = 3103;
const ID_ACC_DETAILS: isize = 3104;
const ID_ACC_LOGOUT: isize = 3105;
const ID_ACC_RELOAD: isize = 3106;

// Page 2: Display
const ID_DISP_THEME: isize = 3201;
const ID_DISP_LANG: isize = 3202;
const ID_DISP_FLOATING: isize = 3203;
const ID_DISP_TRANSPARENCY: isize = 3204;
const ID_DISP_TRAY_QUOTA: isize = 3205;
const ID_DISP_STARTUP: isize = 3206;

// Page 3: Reminders
const ID_REM_MASTER_BASE: isize = 3300; // 3300..3302
const ID_REM_COL_ALL_BASE: isize = 3310; // 3310..3312
const ID_REM_CELL_BASE: isize = 3320; // 3320 + row*3 + col (5 rows x 3 cols)
const ID_REM_LOW_EDIT: isize = 3350;
const ID_REM_LOW_APPLY: isize = 3351;
const ID_REM_BANK_EDIT: isize = 3352;
const ID_REM_BANK_APPLY: isize = 3353;
const ID_REM_TEST: isize = 3354;
const ID_REM_PAUSE: isize = 3355;
const ID_REM_PREVIEW_BUBBLE: isize = 3356;
const ID_REM_OPEN_MESSAGES: isize = 3357;
const ID_REM_MOODS: isize = 3358;
const ID_REM_CELEBRATION: isize = 3359;
const ID_REM_PREVIEW_CELEB: isize = 3360;
const ID_REM_SYS_NOTIF: isize = 3361;
const ID_REM_RETRY_POLICY: isize = 3362;

// Page 4: Mobile (Bark)
const ID_BARK_ENABLE: isize = 3401;
const ID_BARK_KEY_EDIT: isize = 3402;
const ID_BARK_REVEAL: isize = 3403;
const ID_BARK_SAVE: isize = 3404;
const ID_BARK_CLEAR: isize = 3405;
const ID_BARK_TEST: isize = 3406;
const ID_BARK_GET_APP: isize = 3407;
const ID_BARK_TUTORIAL: isize = 3408;

// Page 5: About & Updates
const ID_UPD_AUTO: isize = 3501;
const ID_UPD_REMINDERS: isize = 3502;
const ID_UPD_CHECK: isize = 3503;
const ID_UPD_INSTALL: isize = 3504;
const ID_UPD_CANCEL: isize = 3505;
const ID_UPD_NOTES_BTN: isize = 3506;
const ID_UPD_SNOOZE: isize = 3507;
const ID_UPD_SKIP: isize = 3508;
const ID_UPD_BETA: isize = 3509;
const ID_LINK_GITHUB: isize = 3510;
const ID_LINK_ISSUES: isize = 3511;
const ID_LINK_WEBSITE: isize = 3512;

const MATRIX_CATEGORIES: [NotificationCategory; 5] = [
    NotificationCategory::QuotaExhausted,
    NotificationCategory::QuotaRecovered,
    NotificationCategory::QuotaLow,
    NotificationCategory::BankExpiring72h,
    NotificationCategory::UpdateAvailable,
];

struct SettingsWindowState {
    tx: mpsc::Sender<AppCommand>,
    reveal_key_callback: Box<dyn FnMut() -> Option<String>>,
    syncing: bool,
    bark_revealed: bool,
    current_page: SettingsPage,
    language_copy: QuotaLocalization,
    font_title: HFONT,
    font_body: HFONT,
    bg_brush: HBRUSH,
    controls: Vec<HWND>,
    // Track key dynamic handles for reading user input on command
    hwnd_theme: HWND,
    hwnd_lang: HWND,
    hwnd_transparency: HWND,
    hwnd_transparency_val: HWND,
    hwnd_low_edit: HWND,
    hwnd_bank_edit: HWND,
    hwnd_bark_edit: HWND,
    hwnd_beta_check: HWND,
    beta_currently_enabled: bool,
}

/// Manages the native Win32 5-page Settings window.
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
        reveal_key_callback: Box<dyn FnMut() -> Option<String>>,
    ) -> Self {
        let hinst = current_hinstance();
        let class_name = to_wide(SETTINGS_CLASS);
        // SAFETY: Creating window background brush.
        let bg_brush = unsafe { CreateSolidBrush(0x00F6_F7F9) };

        // SAFETY: `WNDCLASSEXW` is a plain POD struct valid when zeroed.
        let mut wc: WNDCLASSEXW = unsafe { zeroed() };
        wc.cbSize = u32::try_from(size_of::<WNDCLASSEXW>()).unwrap_or(0);
        wc.lpfnWndProc = Some(settings_wnd_proc);
        wc.hInstance = hinst;
        wc.hIcon = load_app_icon(32);
        wc.hIconSm = load_app_icon(16);
        wc.hbrBackground = bg_brush;
        wc.lpszClassName = class_name.as_ptr();
        // SAFETY: Loading standard arrow cursor.
        wc.hCursor = unsafe { LoadCursorW(null_mut(), IDC_ARROW) };
        // SAFETY: Registering our unique settings window class.
        let _ = unsafe { RegisterClassExW(&raw const wc) };

        let title = to_wide("QuotaBar — Settings");
        // SAFETY: Creating the resizable 5-page Settings top-level window.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class_name.as_ptr(),
                title.as_ptr(),
                WS_OVERLAPPEDWINDOW,
                140,
                90,
                960,
                700,
                null_mut(),
                null_mut(),
                hinst,
                null_mut(),
            )
        };

        let state = Box::new(SettingsWindowState {
            tx,
            reveal_key_callback,
            syncing: false,
            bark_revealed: false,
            current_page: SettingsPage::Reminders,
            language_copy: QuotaLocalization::new(quotabar_model::CodexDisplayLanguage::English),
            font_title: create_ui_font(20, true, false),
            font_body: create_ui_font(15, false, false),
            bg_brush,
            controls: Vec::new(),
            hwnd_theme: null_mut(),
            hwnd_lang: null_mut(),
            hwnd_transparency: null_mut(),
            hwnd_transparency_val: null_mut(),
            hwnd_low_edit: null_mut(),
            hwnd_bank_edit: null_mut(),
            hwnd_bark_edit: null_mut(),
            hwnd_beta_check: null_mut(),
            beta_currently_enabled: false,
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
        // SAFETY: Showing and activating our owned Settings window.
        unsafe { ShowWindow(self.hwnd, SW_SHOW) };
        // SAFETY: Bringing Settings window to foreground on user request.
        let _ = unsafe { SetForegroundWindow(self.hwnd) };
        self.visible = true;
    }

    /// Whether the Settings window is currently visible.
    #[must_use]
    pub const fn is_visible(&self) -> bool {
        self.visible
    }

    /// Rebuilds the active Settings page controls from `vm` and `policy`.
    #[allow(clippy::too_many_lines)]
    pub fn render(&mut self, vm: &SettingsRenderState, policy: &NotificationPolicyPreferences) {
        if self.hwnd.is_null() || self.state_ptr.is_null() {
            return;
        }
        apply_dark_titlebar(self.hwnd, vm.dark);
        set_text(self.hwnd, &vm.window_title);

        // SAFETY: `state_ptr` is owned by `self` and accessed only on the UI thread.
        let st = unsafe { &mut *self.state_ptr };
        st.syncing = true;
        st.current_page = vm.selected_page;
        st.language_copy = QuotaLocalization::new(vm.language);
        st.beta_currently_enabled = vm.beta_enabled;
        st.bark_revealed = false;

        // Destroy previous dynamic controls before laying out the active page cleanly.
        for ctl in st.controls.drain(..) {
            if !ctl.is_null() {
                // SAFETY: Destroying child control previously created inside `self.hwnd`.
                unsafe { DestroyWindow(ctl) };
            }
        }
        st.hwnd_theme = null_mut();
        st.hwnd_lang = null_mut();
        st.hwnd_transparency = null_mut();
        st.hwnd_transparency_val = null_mut();
        st.hwnd_low_edit = null_mut();
        st.hwnd_bank_edit = null_mut();
        st.hwnd_bark_edit = null_mut();
        st.hwnd_beta_check = null_mut();

        let copy = st.language_copy;
        let font_title = st.font_title;
        let font_body = st.font_body;
        let parent = self.hwnd;

        // Left navigation sidebar (width 190px)
        st.controls
            .push(add_label(parent, "QuotaBar", 18, 18, 160, 26, font_title));
        st.controls.push(add_label(
            parent,
            &vm.version_badge,
            18,
            46,
            160,
            20,
            font_body,
        ));

        for (idx, page) in SettingsPage::ALL.iter().enumerate() {
            let y = 84 + i32::try_from(idx).unwrap_or(0) * 38;
            let prefix = if *page == vm.selected_page {
                "▸ "
            } else {
                "   "
            };
            let text = format!("{prefix}{}", page.label(&copy));
            let btn = add_button(
                parent,
                &text,
                14,
                y,
                168,
                32,
                ID_NAV_BASE + isize::try_from(idx).unwrap_or(0),
                font_body,
            );
            st.controls.push(btn);
        }

        // Right page canvas (starts at x = 212)
        let cx = 212;
        let cw = 700;

        match vm.selected_page {
            SettingsPage::Account => {
                st.controls.push(add_label(
                    parent,
                    copy.text("Account & quota", "账户与额度", "帳戶與額度"),
                    cx,
                    18,
                    cw,
                    28,
                    font_title,
                ));
                st.controls.push(add_label(
                    parent,
                    copy.text(
                        "Manage your official Codex account and quota.",
                        "管理官方 Codex 账号与额度。",
                        "管理官方 Codex 帳號與額度。",
                    ),
                    cx,
                    50,
                    cw,
                    22,
                    font_body,
                ));
                st.controls.push(add_label(
                    parent,
                    &format!(
                        "{}   {}",
                        vm.account_name,
                        vm.account_status.replace('\n', " · ")
                    ),
                    cx,
                    86,
                    cw,
                    44,
                    font_body,
                ));
                let quota_line = match (vm.primary_remaining, vm.secondary_remaining) {
                    (Some(p), Some(s)) => format!("5h: {p}% remaining   ·   7d: {s}% remaining"),
                    (Some(p), None) => format!("5h: {p}% remaining"),
                    _ => copy
                        .text(
                            "No quota snapshot loaded yet.",
                            "暂未获取额度数据。",
                            "尚未取得額度資料。",
                        )
                        .to_owned(),
                };
                st.controls
                    .push(add_label(parent, &quota_line, cx, 138, cw, 24, font_body));

                let mut bx = cx;
                if vm.signed_in {
                    let r = add_button(
                        parent,
                        copy.text("Refresh", "刷新", "重新整理"),
                        bx,
                        178,
                        100,
                        32,
                        ID_ACC_REFRESH,
                        font_body,
                    );
                    st.controls.push(r);
                    bx += 110;
                    let d = add_button(
                        parent,
                        copy.text("Quota details", "额度详情", "額度詳情"),
                        bx,
                        178,
                        125,
                        32,
                        ID_ACC_DETAILS,
                        font_body,
                    );
                    st.controls.push(d);
                    bx += 135;
                    let lo = add_button(
                        parent,
                        copy.text("Sign out", "退出账号", "登出帳號"),
                        bx,
                        178,
                        110,
                        32,
                        ID_ACC_LOGOUT,
                        font_body,
                    );
                    st.controls.push(lo);
                } else {
                    let b = add_button(
                        parent,
                        copy.text("Sign in", "登录", "登入"),
                        bx,
                        178,
                        100,
                        32,
                        ID_ACC_LOGIN,
                        font_body,
                    );
                    st.controls.push(b);
                    bx += 110;
                    let c = add_button(
                        parent,
                        copy.text("Cancel", "取消", "取消"),
                        bx,
                        178,
                        90,
                        32,
                        ID_ACC_CANCEL,
                        font_body,
                    );
                    st.controls.push(c);
                }

                st.controls.push(add_label(
                    parent,
                    copy.text(
                        "Restart the bundled runtime if quota updates stop working.",
                        "额度持续无法更新时，可重新加载内嵌运行时。",
                        "額度持續無法更新時，可重新載入內嵌執行環境。",
                    ),
                    cx,
                    236,
                    cw,
                    22,
                    font_body,
                ));
                st.controls.push(add_button(
                    parent,
                    copy.text("Reload runtime", "重新加载运行时", "重新載入執行環境"),
                    cx,
                    264,
                    160,
                    32,
                    ID_ACC_RELOAD,
                    font_body,
                ));
                st.controls.push(add_label(
                    parent,
                    copy.text(
                        "Credentials stay in a local isolated account folder.",
                        "凭据保存在本机隔离账号目录。",
                        "憑證儲存在本機隔離帳號目錄。",
                    ),
                    cx,
                    316,
                    cw,
                    22,
                    font_body,
                ));
            }
            SettingsPage::Display => {
                st.controls.push(add_label(
                    parent,
                    copy.text("Display", "显示", "顯示"),
                    cx,
                    18,
                    cw,
                    28,
                    font_title,
                ));
                st.controls.push(add_label(
                    parent,
                    copy.text("Theme", "主题", "主題"),
                    cx,
                    66,
                    180,
                    24,
                    font_body,
                ));
                let theme_cb = add_combo(
                    parent,
                    cx + 190,
                    62,
                    200,
                    140,
                    ID_DISP_THEME,
                    &[
                        copy.text("System theme", "跟随系统主题", "跟隨系統主題"),
                        copy.text("Light", "浅色", "淺色"),
                        copy.text("Dark", "深色", "深色"),
                    ],
                    match vm.theme_pref.as_str() {
                        "light" => 1,
                        "dark" => 2,
                        _ => 0,
                    },
                    font_body,
                );
                st.hwnd_theme = theme_cb;
                st.controls.push(theme_cb);

                st.controls.push(add_label(
                    parent,
                    copy.text("Language", "语言", "語言"),
                    cx,
                    108,
                    180,
                    24,
                    font_body,
                ));
                let lang_cb = add_combo(
                    parent,
                    cx + 190,
                    104,
                    200,
                    160,
                    ID_DISP_LANG,
                    &[
                        copy.text("System language", "跟随系统语言", "跟隨系統語言"),
                        "简体中文",
                        "繁體中文",
                        "English",
                    ],
                    match vm.language_pref.as_str() {
                        "zh-CN" => 1,
                        "zh-TW" => 2,
                        "en" => 3,
                        _ => 0,
                    },
                    font_body,
                );
                st.hwnd_lang = lang_cb;
                st.controls.push(lang_cb);

                st.controls.push(add_checkbox(
                    parent,
                    copy.text("Show floating button", "显示悬浮按钮", "顯示懸浮按鈕"),
                    cx,
                    154,
                    320,
                    26,
                    ID_DISP_FLOATING,
                    vm.floating_enabled,
                    font_body,
                ));

                st.controls.push(add_label(
                    parent,
                    copy.text("Background transparency", "背景透明度", "背景透明度"),
                    cx,
                    196,
                    180,
                    24,
                    font_body,
                ));
                let slider = add_trackbar(
                    parent,
                    cx + 190,
                    192,
                    220,
                    30,
                    ID_DISP_TRANSPARENCY,
                    vm.floating_transparency,
                );
                st.hwnd_transparency = slider;
                st.controls.push(slider);
                let val_lbl = add_label(
                    parent,
                    &format!("{}%", vm.floating_transparency),
                    cx + 420,
                    196,
                    60,
                    24,
                    font_body,
                );
                st.hwnd_transparency_val = val_lbl;
                st.controls.push(val_lbl);

                st.controls.push(add_checkbox(
                    parent,
                    copy.text("Show quota in tray", "托盘显示额度", "系統匣顯示額度"),
                    cx,
                    238,
                    320,
                    26,
                    ID_DISP_TRAY_QUOTA,
                    vm.show_quota_in_tray,
                    font_body,
                ));
                st.controls.push(add_checkbox(
                    parent,
                    copy.text("Launch at login", "登录时启动", "登入時啟動"),
                    cx,
                    276,
                    320,
                    26,
                    ID_DISP_STARTUP,
                    vm.launch_at_login,
                    font_body,
                ));
            }
            SettingsPage::Reminders => {
                st.controls.push(add_label(
                    parent,
                    copy.text(
                        "Quota moods & management",
                        "额度表情与管理",
                        "額度表情與管理",
                    ),
                    cx,
                    18,
                    cw,
                    28,
                    font_title,
                ));
                if vm.policy_load_failed {
                    st.controls.push(add_button(
                        parent,
                        copy.text("Retry loading settings", "重试加载配置", "重試載入設定"),
                        cx,
                        52,
                        180,
                        28,
                        ID_REM_RETRY_POLICY,
                        font_body,
                    ));
                }

                // Channel master toggles
                let channel_labels = [
                    copy.text("Bubble notifications", "气泡通知", "氣泡通知"),
                    copy.text("System notifications", "系统通知", "系統通知"),
                    copy.text("Mobile push", "手机推送", "手機推播"),
                ];
                for (i, ch) in NotificationChannel::ALL.iter().enumerate() {
                    let x = cx + i32::try_from(i).unwrap_or(0) * 205;
                    let cb = add_checkbox(
                        parent,
                        channel_labels[i],
                        x,
                        86,
                        195,
                        24,
                        ID_REM_MASTER_BASE + isize::try_from(i).unwrap_or(0),
                        vm.enabled_channels.contains(ch),
                        font_body,
                    );
                    st.controls.push(cb);
                }

                // Column headers + Select all buttons
                st.controls.push(add_label(
                    parent,
                    copy.text("Reminder content", "提醒内容", "提醒內容"),
                    cx,
                    122,
                    240,
                    22,
                    font_body,
                ));
                let col_titles = [
                    copy.text("Bubble", "气泡", "氣泡"),
                    copy.text("System", "系统", "系統"),
                    copy.text("Mobile", "手机", "手機"),
                ];
                for (c, ch) in NotificationChannel::ALL.iter().enumerate() {
                    let x = cx + 260 + i32::try_from(c).unwrap_or(0) * 110;
                    let btn = add_button(
                        parent,
                        &format!("{} ({})", col_titles[c], copy.text("All", "全选", "全選")),
                        x,
                        118,
                        98,
                        26,
                        ID_REM_COL_ALL_BASE + isize::try_from(c).unwrap_or(0),
                        font_body,
                    );
                    // SAFETY: Enabling column select-all only when channel is enabled.
                    unsafe { EnableWindow(btn, i32::from(vm.enabled_channels.contains(ch))) };
                    st.controls.push(btn);
                }

                // 5 category rows × 3 channel checkboxes
                let row_names = [
                    copy.text("Quota depleted", "额度耗尽", "額度耗盡"),
                    copy.text("Quota restored", "额度恢复", "額度恢復"),
                    copy.text("Quota low", "额度偏低", "額度偏低"),
                    copy.text("Bank expiry", "Bank 到期", "Bank 到期"),
                    copy.text("Software update", "软件有新版本", "軟體有新版本"),
                ];
                for (r, cat) in MATRIX_CATEGORIES.iter().enumerate() {
                    let y = 154 + i32::try_from(r).unwrap_or(0) * 32;
                    st.controls.push(add_label(
                        parent,
                        row_names[r],
                        cx,
                        y + 3,
                        240,
                        22,
                        font_body,
                    ));
                    for (c, ch) in NotificationChannel::ALL.iter().enumerate() {
                        let checked = if *cat == NotificationCategory::BankExpiring72h {
                            policy.bank_channel_selected(*ch) == Some(true)
                        } else {
                            policy.rules.get(cat).is_some_and(|set| set.contains(ch))
                        };
                        let x = cx + 296 + i32::try_from(c).unwrap_or(0) * 110;
                        let id = ID_REM_CELL_BASE + isize::try_from(r * 3 + c).unwrap_or(0);
                        let cb = add_checkbox(parent, "", x, y, 26, 24, id, checked, font_body);
                        // SAFETY: Disabling rule cell when master channel is off.
                        unsafe {
                            EnableWindow(
                                cb,
                                i32::from(
                                    vm.enabled_channels.contains(ch) && !vm.policy_load_failed,
                                ),
                            )
                        };
                        st.controls.push(cb);
                    }
                }

                // Dynamic thresholds row
                let low_str = vm
                    .low_thresholds
                    .iter()
                    .map(i32::to_string)
                    .collect::<Vec<_>>()
                    .join(", ");
                st.controls.push(add_label(
                    parent,
                    copy.text("Low thresholds (%)", "偏低阈值 (%)", "偏低閾值 (%)"),
                    cx,
                    326,
                    150,
                    24,
                    font_body,
                ));
                let low_edit = add_edit(
                    parent,
                    &low_str,
                    cx + 155,
                    322,
                    140,
                    26,
                    ID_REM_LOW_EDIT,
                    false,
                    false,
                    font_body,
                );
                st.hwnd_low_edit = low_edit;
                st.controls.push(low_edit);
                st.controls.push(add_button(
                    parent,
                    copy.text("Apply", "应用", "套用"),
                    cx + 302,
                    322,
                    70,
                    26,
                    ID_REM_LOW_APPLY,
                    font_body,
                ));

                let bank_str = vm
                    .bank_hours
                    .iter()
                    .map(i32::to_string)
                    .collect::<Vec<_>>()
                    .join(", ");
                st.controls.push(add_label(
                    parent,
                    copy.text("Bank hours (h)", "Bank 提前 (小时)", "Bank 提前 (小時)"),
                    cx,
                    360,
                    150,
                    24,
                    font_body,
                ));
                let bank_edit = add_edit(
                    parent,
                    &bank_str,
                    cx + 155,
                    356,
                    140,
                    26,
                    ID_REM_BANK_EDIT,
                    false,
                    false,
                    font_body,
                );
                st.hwnd_bank_edit = bank_edit;
                st.controls.push(bank_edit);
                st.controls.push(add_button(
                    parent,
                    copy.text("Apply", "应用", "套用"),
                    cx + 302,
                    356,
                    70,
                    26,
                    ID_REM_BANK_APPLY,
                    font_body,
                ));

                // Action buttons row
                st.controls.push(add_button(
                    parent,
                    copy.text("Send test notification", "发送测试通知", "傳送測試通知"),
                    cx,
                    400,
                    165,
                    30,
                    ID_REM_TEST,
                    font_body,
                ));
                let pause_lbl = if vm.bubbles_paused {
                    copy.text("Resume bubbles", "恢复气泡", "恢復氣泡")
                } else {
                    copy.text("Pause bubbles 1h", "暂停气泡1小时", "暫停氣泡1小時")
                };
                st.controls.push(add_button(
                    parent,
                    pause_lbl,
                    cx + 175,
                    400,
                    150,
                    30,
                    ID_REM_PAUSE,
                    font_body,
                ));
                st.controls.push(add_button(
                    parent,
                    copy.text("Preview bubble", "预览气泡", "預覽氣泡"),
                    cx + 335,
                    400,
                    120,
                    30,
                    ID_REM_PREVIEW_BUBBLE,
                    font_body,
                ));
                st.controls.push(add_button(
                    parent,
                    copy.text("Messages", "消息提醒", "訊息提醒"),
                    cx + 465,
                    400,
                    110,
                    30,
                    ID_REM_OPEN_MESSAGES,
                    font_body,
                ));

                // Moods & celebration
                st.controls.push(add_checkbox(
                    parent,
                    copy.text("Quota mood mode", "额度表情模式", "額度表情模式"),
                    cx,
                    448,
                    280,
                    24,
                    ID_REM_MOODS,
                    vm.moods_enabled,
                    font_body,
                ));
                st.controls.push(add_checkbox(
                    parent,
                    copy.text(
                        "Celebrate quota recovery",
                        "额度恢复时播放小庆祝",
                        "額度恢復時播放小慶祝",
                    ),
                    cx,
                    480,
                    280,
                    24,
                    ID_REM_CELEBRATION,
                    vm.celebration_enabled,
                    font_body,
                ));
                st.controls.push(add_button(
                    parent,
                    copy.text("Preview celebration", "预览庆祝", "預覽慶祝"),
                    cx + 290,
                    476,
                    150,
                    28,
                    ID_REM_PREVIEW_CELEB,
                    font_body,
                ));
                st.controls.push(add_button(
                    parent,
                    copy.text("Notification settings…", "通知设置…", "通知設定…"),
                    cx,
                    520,
                    180,
                    30,
                    ID_REM_SYS_NOTIF,
                    font_body,
                ));
            }
            SettingsPage::Mobile => {
                st.controls.push(add_label(
                    parent,
                    copy.text("Mobile push", "手机推送", "手機推播"),
                    cx,
                    18,
                    cw,
                    28,
                    font_title,
                ));
                st.controls.push(add_label(
                    parent,
                    copy.text(
                        "Receive quota reminders on iPhone through Bark.",
                        "通过 Bark 在 iPhone 接收额度提醒。",
                        "透過 Bark 在 iPhone 接收額度提醒。",
                    ),
                    cx,
                    50,
                    cw,
                    22,
                    font_body,
                ));
                let bark_en = add_checkbox(
                    parent,
                    copy.text("Enable mobile push", "启用手机推送", "啟用手機推播"),
                    cx,
                    86,
                    260,
                    26,
                    ID_BARK_ENABLE,
                    vm.bark_enabled,
                    font_body,
                );
                // SAFETY: Enabling mobile toggle only when a Device Key is configured.
                unsafe { EnableWindow(bark_en, i32::from(vm.bark_has_key)) };
                st.controls.push(bark_en);

                st.controls.push(add_label(
                    parent,
                    &vm.bark_status_text,
                    cx,
                    120,
                    cw,
                    22,
                    font_body,
                ));
                st.controls
                    .push(add_label(parent, "Device Key", cx, 152, 160, 22, font_body));

                let key_edit = add_edit(
                    parent,
                    "",
                    cx,
                    178,
                    380,
                    28,
                    ID_BARK_KEY_EDIT,
                    true,
                    false,
                    font_body,
                );
                st.hwnd_bark_edit = key_edit;
                st.controls.push(key_edit);
                st.controls.push(add_button(
                    parent,
                    copy.text("Show / Hide", "显示/隐藏", "顯示/隱藏"),
                    cx + 390,
                    178,
                    100,
                    28,
                    ID_BARK_REVEAL,
                    font_body,
                ));

                st.controls.push(add_button(
                    parent,
                    copy.text("Save key", "保存 Key", "儲存 Key"),
                    cx,
                    218,
                    110,
                    30,
                    ID_BARK_SAVE,
                    font_body,
                ));
                let clear_btn = add_button(
                    parent,
                    copy.text("Clear key", "清除 Key", "清除 Key"),
                    cx + 120,
                    218,
                    110,
                    30,
                    ID_BARK_CLEAR,
                    font_body,
                );
                // SAFETY: Enabling Clear key when key or enabled flag is present.
                unsafe { EnableWindow(clear_btn, i32::from(vm.bark_has_key || vm.bark_enabled)) };
                st.controls.push(clear_btn);
                let test_btn = add_button(
                    parent,
                    copy.text("Send test push", "发送测试推送", "傳送測試推播"),
                    cx + 240,
                    218,
                    145,
                    30,
                    ID_BARK_TEST,
                    font_body,
                );
                // SAFETY: Enabling Test push when key is present and not currently sending.
                unsafe { EnableWindow(test_btn, i32::from(vm.bark_has_key && !vm.bark_testing)) };
                st.controls.push(test_btn);

                st.controls.push(add_label(
                    parent,
                    copy.text(
                        "Official server: https://api.day.app · Key secured in Windows Credential Manager.",
                        "官方服务器：https://api.day.app · Key 安全保存在 Windows 凭据管理器。",
                        "官方伺服器：https://api.day.app · Key 安全儲存在 Windows 認證管理員。",
                    ),
                    cx,
                    264,
                    cw,
                    24,
                    font_body,
                ));
                st.controls.push(add_label(
                    parent,
                    copy.text(
                        "1. Install Bark on iPhone  →  2. Copy Device Key after api.day.app/  →  3. Paste, Save, Enable & Test.",
                        "1. 在 iPhone 安装 Bark  →  2. 复制 api.day.app/ 后的 Key  →  3. 粘贴保存、启用并测试。",
                        "1. 在 iPhone 安裝 Bark  →  2. 複製 api.day.app/ 後的 Key  →  3. 貼上儲存、啟用並測試。",
                    ),
                    cx,
                    300,
                    cw,
                    36,
                    font_body,
                ));
                st.controls.push(add_button(
                    parent,
                    copy.text("Get Bark ↗", "获取 Bark ↗", "取得 Bark ↗"),
                    cx,
                    348,
                    140,
                    30,
                    ID_BARK_GET_APP,
                    font_body,
                ));
                st.controls.push(add_button(
                    parent,
                    copy.text(
                        "Read official tutorial ↗",
                        "查看官方教程 ↗",
                        "查看官方教學 ↗",
                    ),
                    cx + 152,
                    348,
                    185,
                    30,
                    ID_BARK_TUTORIAL,
                    font_body,
                ));
            }
            SettingsPage::About => {
                st.controls.push(add_label(
                    parent,
                    copy.text("About app", "关于应用", "關於應用"),
                    cx,
                    18,
                    cw,
                    28,
                    font_title,
                ));
                st.controls.push(add_label(
                    parent,
                    &format!("QuotaBar  {}", vm.display_version),
                    cx,
                    54,
                    cw,
                    24,
                    font_body,
                ));

                st.controls.push(add_checkbox(
                    parent,
                    copy.text(
                        "Automatically check for updates",
                        "自动检查更新",
                        "自動檢查更新",
                    ),
                    cx,
                    90,
                    300,
                    24,
                    ID_UPD_AUTO,
                    vm.automatic_updates,
                    font_body,
                ));
                if vm.policy_active {
                    st.controls.push(add_label(
                        parent,
                        copy.text(
                            "Choose update notification channels in Reminder settings.",
                            "更新提醒渠道请在提醒设置中选择。",
                            "更新提醒管道請在提醒設定中選擇。",
                        ),
                        cx,
                        122,
                        cw,
                        22,
                        font_body,
                    ));
                } else {
                    st.controls.push(add_checkbox(
                        parent,
                        copy.text("Update reminders", "更新提醒", "更新提醒"),
                        cx,
                        120,
                        300,
                        24,
                        ID_UPD_REMINDERS,
                        vm.update_reminders,
                        font_body,
                    ));
                }

                st.controls.push(add_label(
                    parent,
                    &vm.update_status_text.replace('\n', " — "),
                    cx,
                    156,
                    480,
                    42,
                    font_body,
                ));
                let check_btn = add_button(
                    parent,
                    copy.text("Check for updates", "检查更新", "檢查更新"),
                    cx + 490,
                    156,
                    150,
                    30,
                    ID_UPD_CHECK,
                    font_body,
                );
                // SAFETY: Disabling check button while checking or installing.
                unsafe {
                    EnableWindow(
                        check_btn,
                        i32::from(!vm.update_checking && !vm.update_phase.is_busy()),
                    )
                };
                st.controls.push(check_btn);

                if vm.update_checking || vm.update_phase.is_busy() {
                    let prog = add_progress(parent, cx, 204, 640, 12, vm.update_percent);
                    st.controls.push(prog);
                }

                if vm.available_version.is_some() {
                    let inst_btn = add_button(
                        parent,
                        copy.text("Update now", "立即更新", "立即更新"),
                        cx,
                        226,
                        120,
                        30,
                        ID_UPD_INSTALL,
                        font_body,
                    );
                    // SAFETY: Disabling Install while already busy.
                    unsafe { EnableWindow(inst_btn, i32::from(!vm.update_phase.is_busy())) };
                    st.controls.push(inst_btn);
                    st.controls.push(add_button(
                        parent,
                        copy.text("Release notes", "更新内容", "更新內容"),
                        cx + 130,
                        226,
                        125,
                        30,
                        ID_UPD_NOTES_BTN,
                        font_body,
                    ));
                    st.controls.push(add_button(
                        parent,
                        copy.text("Remind later", "稍后提醒", "稍後提醒"),
                        cx + 265,
                        226,
                        120,
                        30,
                        ID_UPD_SNOOZE,
                        font_body,
                    ));
                    st.controls.push(add_button(
                        parent,
                        copy.text("Skip version", "跳过此版本", "跳過此版本"),
                        cx + 395,
                        226,
                        120,
                        30,
                        ID_UPD_SKIP,
                        font_body,
                    ));
                }
                if vm.update_phase.can_cancel() {
                    st.controls.push(add_button(
                        parent,
                        copy.text("Cancel download", "取消下载", "取消下載"),
                        cx + 525,
                        226,
                        130,
                        30,
                        ID_UPD_CANCEL,
                        font_body,
                    ));
                }
                if !vm.release_notes.is_empty() {
                    st.controls.push(add_edit(
                        parent,
                        &vm.release_notes,
                        cx,
                        266,
                        640,
                        76,
                        0,
                        false,
                        true,
                        font_body,
                    ));
                }

                // Beta channel consent card
                let beta_cb = add_checkbox(
                    parent,
                    copy.text("Beta experience", "内测体验", "內測體驗"),
                    cx,
                    362,
                    260,
                    24,
                    ID_UPD_BETA,
                    vm.beta_enabled,
                    font_body,
                );
                // SAFETY: Locking beta checkbox during active handoff.
                unsafe { EnableWindow(beta_cb, i32::from(!vm.beta_busy)) };
                st.hwnd_beta_check = beta_cb;
                st.controls.push(beta_cb);
                st.controls.push(add_label(
                    parent,
                    &vm.beta_state_text,
                    cx,
                    392,
                    cw,
                    24,
                    font_body,
                ));
                st.controls.push(add_label(
                    parent,
                    copy.text(
                        "Beta releases may be unstable. Installation requires your confirmation.",
                        "内测版本可能不稳定，安装需手动确认。",
                        "內測版本可能不穩定，安裝需手動確認。",
                    ),
                    cx,
                    418,
                    cw,
                    22,
                    font_body,
                ));

                // Related links: GitHub, Issues, Official Website
                st.controls.push(add_label(
                    parent,
                    copy.text("Related links", "相关链接", "相關連結"),
                    cx,
                    460,
                    cw,
                    24,
                    font_body,
                ));
                st.controls.push(add_button(
                    parent,
                    "GitHub ↗",
                    cx,
                    492,
                    150,
                    30,
                    ID_LINK_GITHUB,
                    font_body,
                ));
                st.controls.push(add_button(
                    parent,
                    &format!("{} ↗", copy.text("Report an issue", "问题反馈", "問題回報")),
                    cx + 162,
                    492,
                    165,
                    30,
                    ID_LINK_ISSUES,
                    font_body,
                ));
                st.controls.push(add_button(
                    parent,
                    &format!(
                        "{} ↗",
                        copy.text("Official website", "官方网站", "官方網站")
                    ),
                    cx + 339,
                    492,
                    185,
                    30,
                    ID_LINK_WEBSITE,
                    font_body,
                ));
                st.controls.push(add_label(
                    parent,
                    product_links::OFFICIAL_WEBSITE_DISPLAY,
                    cx + 339,
                    526,
                    260,
                    22,
                    font_body,
                ));
            }
        }

        st.syncing = false;
    }

    /// Hides the Settings window cleanly.
    pub fn hide(&mut self) {
        if !self.hwnd.is_null() {
            // SAFETY: Hiding our owned Settings window.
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
            // SAFETY: Destroying owned Settings window.
            unsafe { DestroyWindow(self.hwnd) };
            self.hwnd = null_mut();
        }
        if !self.state_ptr.is_null() {
            // SAFETY: Reclaiming boxed state and releasing GDI fonts/brush.
            let state = unsafe { Box::from_raw(self.state_ptr) };
            if !state.font_title.is_null() {
                // SAFETY: Deleting owned title font.
                unsafe { DeleteObject(state.font_title) };
            }
            if !state.font_body.is_null() {
                // SAFETY: Deleting owned body font.
                unsafe { DeleteObject(state.font_body) };
            }
            if !state.bg_brush.is_null() {
                // SAFETY: Deleting owned brush.
                unsafe { DeleteObject(state.bg_brush) };
            }
            self.state_ptr = null_mut();
        }
    }
}

fn add_label(parent: HWND, text: &str, x: i32, y: i32, w: i32, h: i32, font: HFONT) -> HWND {
    create_ctl(
        parent,
        "STATIC",
        text,
        WS_CHILD | WS_VISIBLE,
        0,
        x,
        y,
        w,
        h,
        0,
        font,
    )
}

#[allow(clippy::too_many_arguments)]
fn add_button(
    parent: HWND,
    text: &str,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    id: isize,
    font: HFONT,
) -> HWND {
    create_ctl(
        parent,
        "BUTTON",
        text,
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | (BS_PUSHBUTTON as u32),
        0,
        x,
        y,
        w,
        h,
        id,
        font,
    )
}

#[allow(clippy::too_many_arguments)]
fn add_checkbox(
    parent: HWND,
    text: &str,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    id: isize,
    checked: bool,
    font: HFONT,
) -> HWND {
    let ctl = create_ctl(
        parent,
        "BUTTON",
        text,
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | (BS_AUTOCHECKBOX as u32),
        0,
        x,
        y,
        w,
        h,
        id,
        font,
    );
    if !ctl.is_null() {
        let state = if checked { BST_CHECKED } else { BST_UNCHECKED };
        // SAFETY: Initializing checkbox checked state.
        unsafe { SendMessageW(ctl, BM_SETCHECK, state as WPARAM, 0) };
    }
    ctl
}

#[allow(clippy::too_many_arguments)]
fn add_combo(
    parent: HWND,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    id: isize,
    items: &[&str],
    selected: usize,
    font: HFONT,
) -> HWND {
    let ctl = create_ctl(
        parent,
        "COMBOBOX",
        "",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP | (CBS_DROPDOWNLIST as u32),
        0,
        x,
        y,
        w,
        h,
        id,
        font,
    );
    if !ctl.is_null() {
        // SAFETY: Clearing combo box items before populating.
        unsafe { SendMessageW(ctl, CB_RESETCONTENT, 0, 0) };
        for item in items {
            let wide = to_wide(item);
            // SAFETY: Adding NUL-terminated UTF-16 item string to combo box.
            unsafe { SendMessageW(ctl, CB_ADDSTRING, 0, wide.as_ptr() as LPARAM) };
        }
        // SAFETY: Selecting current preference index.
        unsafe { SendMessageW(ctl, CB_SETCURSEL, selected, 0) };
    }
    ctl
}

#[allow(clippy::too_many_arguments)]
fn add_edit(
    parent: HWND,
    text: &str,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    id: isize,
    password: bool,
    multiline_readonly: bool,
    font: HFONT,
) -> HWND {
    let mut style = WS_CHILD | WS_VISIBLE | WS_BORDER | WS_TABSTOP | (ES_AUTOHSCROLL as u32);
    if password {
        style |= ES_PASSWORD as u32;
    }
    if multiline_readonly {
        style = WS_CHILD
            | WS_VISIBLE
            | WS_BORDER
            | WS_VSCROLL
            | (ES_MULTILINE as u32)
            | (ES_READONLY as u32);
    }
    create_ctl(
        parent,
        "EDIT",
        text,
        style,
        WS_EX_CLIENTEDGE,
        x,
        y,
        w,
        h,
        id,
        font,
    )
}

fn add_trackbar(parent: HWND, x: i32, y: i32, w: i32, h: i32, id: isize, value: u32) -> HWND {
    let ctl = create_ctl(
        parent,
        "msctls_trackbar32",
        "",
        WS_CHILD | WS_VISIBLE | WS_TABSTOP,
        0,
        x,
        y,
        w,
        h,
        id,
        null_mut(),
    );
    if !ctl.is_null() {
        let range = 100_isize << 16;
        // SAFETY: Setting trackbar range 0..=100.
        unsafe { SendMessageW(ctl, TBM_SETRANGE, 1, range) };
        // SAFETY: Setting trackbar initial thumb position.
        unsafe {
            SendMessageW(
                ctl,
                TBM_SETPOS,
                1,
                isize::try_from(value.min(100)).unwrap_or(0),
            )
        };
    }
    ctl
}

fn add_progress(parent: HWND, x: i32, y: i32, w: i32, h: i32, value: u32) -> HWND {
    let ctl = create_ctl(
        parent,
        "msctls_progress32",
        "",
        WS_CHILD | WS_VISIBLE,
        0,
        x,
        y,
        w,
        h,
        0,
        null_mut(),
    );
    if !ctl.is_null() {
        let range = 100_isize << 16;
        // SAFETY: Setting progress bar range 0..=100.
        unsafe { SendMessageW(ctl, PBM_SETRANGE, 0, range) };
        // SAFETY: Setting progress bar current value.
        unsafe {
            SendMessageW(
                ctl,
                PBM_SETPOS,
                usize::try_from(value.min(100)).unwrap_or(0),
                0,
            )
        };
    }
    ctl
}

#[allow(clippy::too_many_arguments)]
fn create_ctl(
    parent: HWND,
    class: &str,
    text: &str,
    style: u32,
    ex_style: u32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    id: isize,
    font: HFONT,
) -> HWND {
    let cls = to_wide(class);
    let wide_text = to_wide(text);
    // SAFETY: Creating a child control inside `parent`.
    let hwnd = unsafe {
        CreateWindowExW(
            ex_style,
            cls.as_ptr(),
            wide_text.as_ptr(),
            style,
            x,
            y,
            w,
            h,
            parent,
            id as *mut core::ffi::c_void,
            current_hinstance(),
            null_mut(),
        )
    };
    if !hwnd.is_null() && !font.is_null() {
        // SAFETY: Setting UI font on the child control.
        unsafe { SendMessageW(hwnd, WM_SETFONT, font as WPARAM, 1) };
    }
    hwnd
}

fn set_text(hwnd: HWND, text: &str) {
    if !hwnd.is_null() {
        let wide = to_wide(text);
        // SAFETY: Setting window/control text.
        unsafe { SetWindowTextW(hwnd, wide.as_ptr()) };
    }
}

fn get_text(hwnd: HWND) -> String {
    if hwnd.is_null() {
        return String::new();
    }
    // SAFETY: Querying UTF-16 text length of an owned edit control.
    let len = unsafe { GetWindowTextLengthW(hwnd) };
    if len <= 0 {
        return String::new();
    }
    let mut buf = vec![0_u16; usize::try_from(len).unwrap_or(0) + 1];
    // SAFETY: Reading window text into buffer sized `len + 1`.
    let _ = unsafe {
        GetWindowTextW(
            hwnd,
            buf.as_mut_ptr(),
            i32::try_from(buf.len()).unwrap_or(0),
        )
    };
    from_wide_slice(&buf)
}

fn is_checked(hwnd: HWND) -> bool {
    if hwnd.is_null() {
        return false;
    }
    // SAFETY: Querying checkbox state on an owned button control.
    let state = unsafe { SendMessageW(hwnd, BM_GETCHECK, 0, 0) };
    state == isize::try_from(BST_CHECKED).unwrap_or(1)
}

fn parse_csv_ints(raw: &str) -> Vec<i32> {
    raw.split([',', ' ', ';', '，'])
        .filter_map(|part| part.trim().parse::<i32>().ok())
        .collect()
}

fn confirm_beta_dialog(hwnd: HWND, step: u8, copy: &QuotaLocalization) -> bool {
    let title = if step == 1 {
        copy.text(
            "Enable beta experience (1 / 2)",
            "开启内测体验（1 / 2）",
            "開啟內測體驗（1 / 2）",
        )
    } else {
        copy.text(
            "Confirm beta experience (2 / 2)",
            "确认开启内测体验（2 / 2）",
            "確認開啟內測體驗（2 / 2）",
        )
    };
    let message = if step == 1 {
        copy.text(
            "Beta releases may be unstable and contain unfinished changes. Continue?",
            "内测版本可能不稳定，并包含尚未完成的改动。是否继续？",
            "內測版本可能不穩定，並包含尚未完成的變更。是否繼續？",
        )
    } else {
        copy.text(
            "You may receive beta updates. Installation still requires your action. Enable?",
            "开启后可收到内测更新，安装仍需手动操作。确认开启？",
            "開啟後可收到內測更新，安裝仍需手動操作。確認開啟？",
        )
    };
    let t = to_wide(title);
    let m = to_wide(message);
    // SAFETY: Showing standard modal confirmation dialog owned by `hwnd`.
    let res = unsafe {
        MessageBoxW(
            hwnd,
            m.as_ptr(),
            t.as_ptr(),
            MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2,
        )
    };
    res == IDYES
}

#[allow(clippy::too_many_lines)]
unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: Reading `GWLP_USERDATA` stored by `SettingsWindow::new`.
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut SettingsWindowState;
    if ptr.is_null() {
        // SAFETY: Default procedure prior to state attachment.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    // SAFETY: `ptr` is valid while `SettingsWindow` is alive on the UI thread.
    let state = unsafe { &mut *ptr };

    match msg {
        WM_CLOSE => {
            // SAFETY: Hiding Settings window instead of destroying on close button.
            unsafe { ShowWindow(hwnd, SW_HIDE) };
            0
        }
        WM_HSCROLL => {
            if !state.syncing
                && (lparam as HWND) == state.hwnd_transparency
                && !state.hwnd_transparency.is_null()
            {
                const TBM_GETPOS_MSG: u32 = 0x0400;
                // SAFETY: Reading current trackbar thumb position (0..=100).
                let pos = unsafe { SendMessageW(state.hwnd_transparency, TBM_GETPOS_MSG, 0, 0) };
                let clamped = pos.clamp(0, 100);
                set_text(state.hwnd_transparency_val, &format!("{clamped}%"));
                #[allow(clippy::cast_precision_loss)]
                let _ = state
                    .tx
                    .send(AppCommand::SetFloatingTransparency(clamped as f64));
            }
            0
        }
        WM_COMMAND => {
            if state.syncing {
                return 0;
            }
            let id = isize::try_from(wparam & 0xFFFF).unwrap_or(0);
            let notify_code = u32::try_from((wparam >> 16) & 0xFFFF).unwrap_or(0);
            let ctl_hwnd = lparam as HWND;

            if (ID_NAV_BASE..ID_NAV_BASE + 5).contains(&id) {
                let idx = usize::try_from(id - ID_NAV_BASE).unwrap_or(0);
                if let Some(&page) = SettingsPage::ALL.get(idx) {
                    let _ = state.tx.send(AppCommand::SelectSettingsPage(page));
                }
                return 0;
            }

            if (ID_REM_MASTER_BASE..ID_REM_MASTER_BASE + 3).contains(&id) {
                let idx = usize::try_from(id - ID_REM_MASTER_BASE).unwrap_or(0);
                if let Some(&ch) = NotificationChannel::ALL.get(idx) {
                    let _ = state.tx.send(AppCommand::SetNotificationChannel {
                        channel: ch,
                        enabled: is_checked(ctl_hwnd),
                    });
                }
                return 0;
            }

            if (ID_REM_COL_ALL_BASE..ID_REM_COL_ALL_BASE + 3).contains(&id) {
                let idx = usize::try_from(id - ID_REM_COL_ALL_BASE).unwrap_or(0);
                if let Some(&ch) = NotificationChannel::ALL.get(idx) {
                    let _ = state.tx.send(AppCommand::ToggleNotificationColumn(ch));
                }
                return 0;
            }

            if (ID_REM_CELL_BASE..ID_REM_CELL_BASE + 15).contains(&id) {
                let flat = usize::try_from(id - ID_REM_CELL_BASE).unwrap_or(0);
                let row = flat / 3;
                let col = flat % 3;
                if let (Some(&category), Some(&channel)) = (
                    MATRIX_CATEGORIES.get(row),
                    NotificationChannel::ALL.get(col),
                ) {
                    let _ = state
                        .tx
                        .send(AppCommand::ToggleNotificationRule { category, channel });
                }
                return 0;
            }

            match id {
                ID_ACC_LOGIN => {
                    let _ = state.tx.send(AppCommand::Login);
                }
                ID_ACC_CANCEL => {
                    let _ = state.tx.send(AppCommand::CancelLogin);
                }
                ID_ACC_REFRESH => {
                    let _ = state.tx.send(AppCommand::Refresh);
                }
                ID_ACC_DETAILS => {
                    let _ = state.tx.send(AppCommand::ToggleTrayDetail {
                        cursor: quotabar_model::Point::new(100.0, 100.0),
                        work_area_bottom: 1000.0,
                    });
                }
                ID_ACC_LOGOUT => {
                    let _ = state.tx.send(AppCommand::Logout);
                }
                ID_ACC_RELOAD => {
                    let _ = state.tx.send(AppCommand::ReloadRuntime);
                }
                ID_DISP_THEME if notify_code == CBN_SELCHANGE => {
                    // SAFETY: Querying selected theme index from combo box.
                    let idx = unsafe { SendMessageW(state.hwnd_theme, CB_GETCURSEL, 0, 0) };
                    let theme = match idx {
                        1 => "light",
                        2 => "dark",
                        _ => "system",
                    };
                    let _ = state.tx.send(AppCommand::SetTheme(theme.to_owned()));
                }
                ID_DISP_LANG if notify_code == CBN_SELCHANGE => {
                    // SAFETY: Querying selected language index from combo box.
                    let idx = unsafe { SendMessageW(state.hwnd_lang, CB_GETCURSEL, 0, 0) };
                    let lang = match idx {
                        1 => "zh-CN",
                        2 => "zh-TW",
                        3 => "en",
                        _ => "system",
                    };
                    let _ = state.tx.send(AppCommand::SetLanguage(lang.to_owned()));
                }
                ID_DISP_FLOATING => {
                    let _ = state
                        .tx
                        .send(AppCommand::SetFloatingEnabled(is_checked(ctl_hwnd)));
                }
                ID_DISP_TRAY_QUOTA => {
                    let _ = state
                        .tx
                        .send(AppCommand::SetShowQuotaInTray(is_checked(ctl_hwnd)));
                }
                ID_DISP_STARTUP => {
                    let _ = state
                        .tx
                        .send(AppCommand::SetLaunchAtLogin(is_checked(ctl_hwnd)));
                }
                ID_REM_LOW_APPLY => {
                    let vals = parse_csv_ints(&get_text(state.hwnd_low_edit));
                    let _ = state.tx.send(AppCommand::SetLowThresholds(vals));
                }
                ID_REM_BANK_APPLY => {
                    let vals = parse_csv_ints(&get_text(state.hwnd_bank_edit));
                    let _ = state.tx.send(AppCommand::SetBankHours(vals));
                }
                ID_REM_TEST => {
                    let _ = state.tx.send(AppCommand::SendTestNotification);
                }
                ID_REM_PAUSE => {
                    let _ = state.tx.send(AppCommand::ToggleBubblePause);
                }
                ID_REM_PREVIEW_BUBBLE => {
                    let _ = state.tx.send(AppCommand::PreviewBubble);
                }
                ID_REM_OPEN_MESSAGES => {
                    let _ = state.tx.send(AppCommand::OpenMessages);
                }
                ID_REM_MOODS => {
                    let _ = state
                        .tx
                        .send(AppCommand::SetMoodsEnabled(is_checked(ctl_hwnd)));
                }
                ID_REM_CELEBRATION => {
                    let _ = state
                        .tx
                        .send(AppCommand::SetCelebrationEnabled(is_checked(ctl_hwnd)));
                }
                ID_REM_PREVIEW_CELEB => {
                    let _ = state.tx.send(AppCommand::PreviewCelebration);
                }
                ID_REM_SYS_NOTIF => {
                    let _ = state.tx.send(AppCommand::OpenSystemNotificationSettings);
                }
                ID_REM_RETRY_POLICY => {
                    let _ = state.tx.send(AppCommand::RetryNotificationPolicy);
                }
                ID_BARK_ENABLE => {
                    let _ = state.tx.send(AppCommand::SetNotificationChannel {
                        channel: NotificationChannel::Mobile,
                        enabled: is_checked(ctl_hwnd),
                    });
                }
                ID_BARK_REVEAL => {
                    state.bark_revealed = !state.bark_revealed;
                    if state.bark_revealed {
                        if get_text(state.hwnd_bark_edit).trim().is_empty()
                            && let Some(saved) = (state.reveal_key_callback)()
                        {
                            set_text(state.hwnd_bark_edit, &saved);
                        }
                        // SAFETY: Revealing edit box text by clearing password mask char.
                        unsafe { SendMessageW(state.hwnd_bark_edit, EM_SETPASSWORDCHAR, 0, 0) };
                    } else {
                        // SAFETY: Restoring bullet password mask char (`*` = 0x2022).
                        unsafe {
                            SendMessageW(state.hwnd_bark_edit, EM_SETPASSWORDCHAR, 0x2022, 0)
                        };
                    }
                }
                ID_BARK_SAVE => {
                    let draft = get_text(state.hwnd_bark_edit);
                    set_text(state.hwnd_bark_edit, "");
                    let _ = state.tx.send(AppCommand::SaveBarkKey(draft));
                }
                ID_BARK_CLEAR => {
                    set_text(state.hwnd_bark_edit, "");
                    let _ = state.tx.send(AppCommand::ClearBarkKey);
                }
                ID_BARK_TEST => {
                    let _ = state.tx.send(AppCommand::SendBarkTestPush);
                }
                ID_BARK_GET_APP => {
                    let _ = state
                        .tx
                        .send(AppCommand::OpenExternalUrl(BARK_APP_STORE_URL.to_owned()));
                }
                ID_BARK_TUTORIAL => {
                    let _ = state
                        .tx
                        .send(AppCommand::OpenExternalUrl(BARK_TUTORIAL_URL.to_owned()));
                }
                ID_UPD_AUTO => {
                    let _ = state
                        .tx
                        .send(AppCommand::SetAutomaticUpdates(is_checked(ctl_hwnd)));
                }
                ID_UPD_REMINDERS => {
                    let _ = state
                        .tx
                        .send(AppCommand::SetUpdateReminders(is_checked(ctl_hwnd)));
                }
                ID_UPD_CHECK => {
                    let _ = state.tx.send(AppCommand::CheckForUpdates);
                }
                ID_UPD_INSTALL => {
                    let _ = state.tx.send(AppCommand::InstallUpdate);
                }
                ID_UPD_CANCEL => {
                    let _ = state.tx.send(AppCommand::CancelUpdate);
                }
                ID_UPD_NOTES_BTN => {
                    let _ = state.tx.send(AppCommand::OpenReleaseNotes);
                }
                ID_UPD_SNOOZE => {
                    let _ = state.tx.send(AppCommand::SnoozeUpdate);
                }
                ID_UPD_SKIP => {
                    let _ = state.tx.send(AppCommand::SkipUpdate);
                }
                ID_UPD_BETA => {
                    let target = is_checked(ctl_hwnd);
                    let (c1, c2) = if target && !state.beta_currently_enabled {
                        let s1 = confirm_beta_dialog(hwnd, 1, &state.language_copy);
                        let s2 = if s1 {
                            confirm_beta_dialog(hwnd, 2, &state.language_copy)
                        } else {
                            false
                        };
                        (s1, s2)
                    } else {
                        (false, false)
                    };
                    let _ = state.tx.send(AppCommand::SetBetaEnabled {
                        enabled: target,
                        confirmed_step1: c1,
                        confirmed_step2: c2,
                    });
                }
                ID_LINK_GITHUB => {
                    let _ = state.tx.send(AppCommand::OpenExternalUrl(
                        product_links::REPOSITORY.to_owned(),
                    ));
                }
                ID_LINK_ISSUES => {
                    let _ = state.tx.send(AppCommand::OpenExternalUrl(
                        product_links::ISSUES.to_owned(),
                    ));
                }
                ID_LINK_WEBSITE => {
                    let _ = state.tx.send(AppCommand::OpenExternalUrl(
                        product_links::OFFICIAL_WEBSITE.to_owned(),
                    ));
                }
                _ => {}
            }
            0
        }
        _ => {
            // SAFETY: Default window procedure for unhandled messages.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}
