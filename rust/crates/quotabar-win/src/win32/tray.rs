//! Windows system tray icon (`Shell_NotifyIconW`), balloon notifications, and shared
//! trilingual context popup menu.

use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};

use quotabar_model::product_links;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, HICON, MF_CHECKED, MF_SEPARATOR, MF_STRING,
    MF_UNCHECKED, PostMessageW, SetForegroundWindow, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON,
    TrackPopupMenuEx, WM_NULL,
};

use crate::view_model::{AppCommand, MenuLabels, SettingsPage, TrayRenderState};
use crate::win32::platform::{
    copy_to_wide_buf, cursor_pos, load_app_icon, to_wide, work_area_for_point,
};

/// Custom window message delivered when user interacts with the tray icon.
pub const WM_TRAY_CALLBACK: u32 = 0x8000 + 1;

const TRAY_ICON_ID: u32 = 1;

const CMD_DETAILS: usize = 1001;
const CMD_REFRESH: usize = 1002;
const CMD_MESSAGES: usize = 1003;
const CMD_FLOATING: usize = 1004;
const CMD_CHECK_UPDATES: usize = 1005;
const CMD_WEBSITE: usize = 1006;
const CMD_AUTH: usize = 1007;
const CMD_SETTINGS: usize = 1008;
const CMD_QUIT: usize = 1009;

/// Manages the Windows taskbar notification area icon and balloon notifications.
pub struct TrayIcon {
    hwnd: HWND,
    icon: HICON,
    added: bool,
    active_balloon_id: Option<String>,
    last_labels: Option<MenuLabels>,
}

impl TrayIcon {
    /// Creates and registers the tray icon bound to controller window `hwnd`.
    #[must_use]
    pub fn new(hwnd: HWND) -> Self {
        let icon = load_app_icon(32);
        let mut tray = Self {
            hwnd,
            icon,
            added: false,
            active_balloon_id: None,
            last_labels: None,
        };
        tray.add("QuotaBar");
        tray
    }

    /// Re-registers the tray icon (called on startup and on `TaskbarCreated`).
    pub fn add(&mut self, tooltip: &str) {
        let mut nid = self.base_nid();
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.uCallbackMessage = WM_TRAY_CALLBACK;
        nid.hIcon = self.icon;
        copy_to_wide_buf(tooltip, &mut nid.szTip);
        // SAFETY: `nid` has valid `cbSize`, valid `hwnd`, and NUL-terminated `szTip`.
        self.added = unsafe { Shell_NotifyIconW(NIM_ADD, &raw const nid) } != 0;
    }

    /// Updates the tray tooltip and cached trilingual menu labels.
    pub fn update(&mut self, state: &TrayRenderState) {
        self.last_labels = Some(state.menu.clone());
        if !self.added {
            self.add(&state.tooltip);
            return;
        }
        let mut nid = self.base_nid();
        nid.uFlags = NIF_TIP;
        copy_to_wide_buf(&state.tooltip, &mut nid.szTip);
        // SAFETY: `nid` is a valid `NOTIFYICONDATAW` updating the tooltip for our registered icon.
        let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &raw const nid) };
    }

    /// Shows a Windows system balloon notification attached to the tray icon.
    pub fn show_balloon(&mut self, id: String, title: &str, body: &str) {
        if !self.added {
            self.add("QuotaBar");
        }
        self.active_balloon_id = Some(id);
        let mut nid = self.base_nid();
        nid.uFlags = NIF_INFO;
        nid.dwInfoFlags = NIIF_INFO;
        copy_to_wide_buf(title, &mut nid.szInfoTitle);
        copy_to_wide_buf(body, &mut nid.szInfo);
        // SAFETY: `nid` has valid `cbSize` and NUL-terminated UTF-16 `szInfoTitle` and `szInfo`.
        let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &raw const nid) };
    }

    /// Returns the ID of the currently displayed balloon notification, if any.
    #[must_use]
    pub fn active_balloon_id(&self) -> Option<&str> {
        self.active_balloon_id.as_deref()
    }

    /// Clears the tracked active balloon notification ID.
    pub fn clear_active_balloon(&mut self) {
        self.active_balloon_id = None;
    }

    /// Displays the trilingual context popup menu at the current cursor location and maps
    /// the selected menu item to an [`AppCommand`].
    #[must_use]
    pub fn show_context_menu(&self, anchor_hwnd: HWND) -> Option<AppCommand> {
        let labels = self.last_labels.as_ref()?;
        show_shared_context_menu(anchor_hwnd, labels)
    }

    /// Removes the tray icon from the Windows notification area.
    pub fn remove(&mut self) {
        if !self.added {
            return;
        }
        let nid = self.base_nid();
        // SAFETY: Removing our previously registered tray icon.
        let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &raw const nid) };
        self.added = false;
    }

    fn base_nid(&self) -> NOTIFYICONDATAW {
        // SAFETY: `NOTIFYICONDATAW` is a C POD struct valid when zero-initialized.
        let mut nid: NOTIFYICONDATAW = unsafe { zeroed() };
        nid.cbSize = u32::try_from(size_of::<NOTIFYICONDATAW>()).unwrap_or(0);
        nid.hWnd = self.hwnd;
        nid.uID = TRAY_ICON_ID;
        nid
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        self.remove();
    }
}

/// Shows the shared trilingual context menu at the cursor and returns the selected command.
#[must_use]
pub fn show_shared_context_menu(owner_hwnd: HWND, labels: &MenuLabels) -> Option<AppCommand> {
    // SAFETY: Creating a fresh Win32 popup menu handle.
    let menu = unsafe { CreatePopupMenu() };
    if menu.is_null() {
        return None;
    }

    append_item(menu, MF_STRING, CMD_DETAILS, &labels.quota_details);
    append_item(menu, MF_STRING, CMD_REFRESH, &labels.refresh);
    append_item(menu, MF_STRING, CMD_MESSAGES, &labels.messages);
    append_sep(menu);
    let float_flags = MF_STRING
        | if labels.floating_checked {
            MF_CHECKED
        } else {
            MF_UNCHECKED
        };
    append_item(menu, float_flags, CMD_FLOATING, &labels.show_floating);
    append_sep(menu);
    append_item(menu, MF_STRING, CMD_CHECK_UPDATES, &labels.check_updates);
    append_item(menu, MF_STRING, CMD_WEBSITE, &labels.official_website);
    append_item(menu, MF_STRING, CMD_AUTH, &labels.auth_action);
    append_item(menu, MF_STRING, CMD_SETTINGS, &labels.settings);
    append_sep(menu);
    append_item(menu, MF_STRING, CMD_QUIT, &labels.quit);

    let pt = cursor_pos();
    // SAFETY: Bringing the owner window to foreground is required by Win32 `TrackPopupMenuEx`
    // so clicking outside dismisses the menu cleanly.
    let _ = unsafe { SetForegroundWindow(owner_hwnd) };

    #[allow(clippy::cast_possible_truncation)]
    let (x, y) = (pt.x.round() as i32, pt.y.round() as i32);
    // SAFETY: `menu` and `owner_hwnd` are valid; `TPM_RETURNCMD` returns the selected command ID.
    let chosen = unsafe {
        TrackPopupMenuEx(
            menu,
            TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
            x,
            y,
            owner_hwnd,
            null(),
        )
    };
    // SAFETY: Standard Win32 post-menu task-switch workaround (`WM_NULL`).
    let _ = unsafe { PostMessageW(owner_hwnd, WM_NULL, 0, 0) };
    // SAFETY: Destroying the popup menu created above.
    let _ = unsafe { DestroyMenu(menu) };

    let cmd_id = usize::try_from(chosen).unwrap_or(0);
    match cmd_id {
        CMD_DETAILS => {
            let area = work_area_for_point(pt);
            Some(AppCommand::ToggleTrayDetail {
                cursor: pt,
                work_area_bottom: area.y + area.height,
            })
        }
        CMD_REFRESH => Some(AppCommand::Refresh),
        CMD_MESSAGES => Some(AppCommand::OpenMessages),
        CMD_FLOATING => Some(AppCommand::SetFloatingEnabled(!labels.floating_checked)),
        CMD_CHECK_UPDATES => Some(AppCommand::CheckForUpdates),
        CMD_WEBSITE => Some(AppCommand::OpenExternalUrl(
            product_links::OFFICIAL_WEBSITE.to_owned(),
        )),
        CMD_AUTH => Some(if labels.signed_in {
            AppCommand::ReloadRuntime
        } else {
            AppCommand::Login
        }),
        CMD_SETTINGS => Some(AppCommand::OpenSettings(None)),
        CMD_QUIT => Some(AppCommand::Quit),
        _ => None,
    }
}

fn append_item(menu: *mut core::ffi::c_void, flags: u32, id: usize, text: &str) {
    let wide = to_wide(text);
    // SAFETY: `menu` is a valid `HMENU` and `wide` is NUL-terminated UTF-16.
    let _ = unsafe { AppendMenuW(menu, flags, id, wide.as_ptr()) };
}

fn append_sep(menu: *mut core::ffi::c_void) {
    // SAFETY: Appending a separator item to valid `HMENU`.
    let _ = unsafe { AppendMenuW(menu, MF_SEPARATOR, 0, null()) };
}
