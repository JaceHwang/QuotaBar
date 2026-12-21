//! Win32 platform utilities: UTF-16 encoding, DPI, monitor work areas, Registry theme & autostart,
//! URL opening, timezone/locale detection, disk space, and native fonts/icons.

use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::path::Path;
use std::ptr::{null, null_mut};

use quotabar_model::{Point, Rect, TimeZoneOffset, WorkArea};
use windows_sys::Win32::Foundation::{GetLastError, HINSTANCE, HWND, POINT, RECT};
use windows_sys::Win32::Globalization::GetUserDefaultLocaleName;
use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DwmSetWindowAttribute};
use windows_sys::Win32::Graphics::Gdi::{
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateFontW, DEFAULT_CHARSET, DEFAULT_PITCH,
    FF_DONTCARE, FW_BOLD, FW_NORMAL, FW_SEMIBOLD, GetMonitorInfoW, HFONT, MONITOR_DEFAULTTONEAREST,
    MONITORINFO, MonitorFromPoint, OUT_DEFAULT_PRECIS,
};
use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_DWORD, REG_SZ, RegCloseKey,
    RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};
use windows_sys::Win32::System::SystemInformation::OSVERSIONINFOW;
use windows_sys::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetWindowRect, HICON, IMAGE_ICON, LR_DEFAULTSIZE, LR_SHARED, LoadImageW,
    SW_SHOWNORMAL,
};

use crate::paths::{PERSONALIZE_REGISTRY_SUBKEY, RUN_REGISTRY_SUBKEY, RUN_REGISTRY_VALUE};

#[link(name = "ntdll")]
unsafe extern "system" {
    fn RtlGetVersion(lp_version_information: *mut OSVERSIONINFOW) -> i32;
}

/// Encodes a Rust string slice as a NUL-terminated UTF-16 vector.
#[must_use]
pub fn to_wide(text: &str) -> Vec<u16> {
    let mut out: Vec<u16> = text.encode_utf16().collect();
    out.push(0);
    out
}

/// Copies a Rust string into a fixed-size UTF-16 buffer, always NUL-terminating.
pub fn copy_to_wide_buf<const N: usize>(text: &str, dest: &mut [u16; N]) {
    dest.fill(0);
    if N == 0 {
        return;
    }
    for (slot, unit) in dest.iter_mut().take(N - 1).zip(text.encode_utf16()) {
        *slot = unit;
    }
}

/// Decodes a NUL-terminated UTF-16 buffer into a `String`.
#[must_use]
pub fn from_wide_slice(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

/// Enables Per-Monitor V2 DPI awareness for crisp `HiDPI` rendering across multi-monitor setups.
pub fn enable_per_monitor_v2_dpi() {
    // SAFETY: `SetProcessDpiAwarenessContext` is safe to invoke once at process startup.
    let _ = unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

/// Returns the `HINSTANCE` of the current `QuotaBar.exe` module.
#[must_use]
pub fn current_hinstance() -> HINSTANCE {
    // SAFETY: Passing null returns the module handle of the current executable.
    unsafe { GetModuleHandleW(null()) }
}

/// Loads the embedded `QuotaBar` application icon (resource ID 1) at the requested size.
#[must_use]
pub fn load_app_icon(size_px: i32) -> HICON {
    let hinst = current_hinstance();
    let id = std::ptr::without_provenance::<u16>(1);
    // SAFETY: Loading numeric resource ID 1 from the current module with valid dimensions.
    unsafe {
        LoadImageW(
            hinst,
            id,
            IMAGE_ICON,
            size_px,
            size_px,
            if size_px == 0 {
                LR_DEFAULTSIZE | LR_SHARED
            } else {
                LR_SHARED
            },
        )
    }
}

/// Returns `true` if `text` contains any CJK Unified Ideograph or CJK punctuation code point.
#[must_use]
pub fn contains_cjk(text: &str) -> bool {
    text.chars().any(|ch| {
        matches!(
            ch as u32,
            0x3000..=0x303F | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF
        )
    })
}

/// Creates a `ClearType` UI font (`Microsoft YaHei UI` for CJK, `Segoe UI` for Latin/English).
#[must_use]
pub fn create_ui_font_for_lang(height_px: i32, bold: bool, semibold: bool, cjk: bool) -> HFONT {
    let weight = if bold {
        FW_BOLD
    } else if semibold {
        FW_SEMIBOLD
    } else {
        FW_NORMAL
    };
    let face = to_wide(if cjk {
        "Microsoft YaHei UI"
    } else {
        "Segoe UI"
    });
    // SAFETY: All parameters are valid Win32 font creation constants and `face` is NUL-terminated.
    unsafe {
        CreateFontW(
            -height_px.abs().max(8),
            0,
            0,
            0,
            i32::try_from(weight).unwrap_or(400),
            0,
            0,
            0,
            u32::from(DEFAULT_CHARSET),
            u32::from(OUT_DEFAULT_PRECIS),
            u32::from(CLIP_DEFAULT_PRECIS),
            u32::from(CLEARTYPE_QUALITY),
            u32::from(DEFAULT_PITCH | FF_DONTCARE),
            face.as_ptr(),
        )
    }
}

/// Creates a Segoe UI `ClearType` font at the requested pixel height and weight.
#[must_use]
pub fn create_ui_font(height_px: i32, bold: bool, semibold: bool) -> HFONT {
    create_ui_font_for_lang(height_px, bold, semibold, false)
}

/// Applies Windows 11 dark titlebar attribute (`DWMWA_USE_IMMERSIVE_DARK_MODE = 20`) to a top-level window.
pub(crate) fn apply_dark_titlebar(hwnd: HWND, dark: bool) {
    const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
    let value: i32 = i32::from(dark);
    // SAFETY: `hwnd` is a valid top-level window and `value` points to a 4-byte `BOOL`.
    let _ = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&raw const value).cast::<c_void>(),
            u32::try_from(size_of::<i32>()).unwrap_or(4),
        )
    };
}

/// Returns whether `hwnd` is currently uncloaked on the active virtual desktop.
#[must_use]
pub(crate) fn is_on_current_desktop(hwnd: HWND) -> bool {
    const DWMWA_CLOAKED: u32 = 14;
    if hwnd.is_null() {
        return false;
    }
    let mut cloaked: u32 = 0;
    // SAFETY: `cloaked` is a valid 4-byte output buffer for `DwmGetWindowAttribute`.
    let hr = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&raw mut cloaked).cast::<c_void>(),
            u32::try_from(size_of::<u32>()).unwrap_or(4),
        )
    };
    hr != 0 || cloaked == 0
}

/// Returns the DPI scale factor (`>= 1.0`) for `hwnd`.
#[must_use]
pub(crate) fn dpi_scale_for_window(hwnd: HWND) -> f64 {
    if hwnd.is_null() {
        return 1.0;
    }
    // SAFETY: `GetDpiForWindow` returns the DPI for a valid window handle or 0 on failure.
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi == 0 { 1.0 } else { f64::from(dpi) / 96.0 }
}

/// Returns the current cursor position in physical screen pixels.
#[must_use]
pub fn cursor_pos() -> Point {
    let mut pt = POINT { x: 0, y: 0 };
    // SAFETY: `pt` is a valid writable `POINT` struct.
    let _ = unsafe { GetCursorPos(&raw mut pt) };
    Point::new(f64::from(pt.x), f64::from(pt.y))
}

/// Returns the physical bounding rectangle of `hwnd`, or `None` if unavailable.
#[must_use]
pub(crate) fn window_rect(hwnd: HWND) -> Option<Rect> {
    if hwnd.is_null() {
        return None;
    }
    let mut r = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: `r` is a valid writable `RECT` struct.
    let ok = unsafe { GetWindowRect(hwnd, &raw mut r) };
    if ok == 0 {
        return None;
    }
    Some(Rect::new(
        f64::from(r.left),
        f64::from(r.top),
        f64::from(r.right - r.left),
        f64::from(r.bottom - r.top),
    ))
}

/// Returns the monitor [`WorkArea`] in physical pixels containing `point`.
#[must_use]
pub fn work_area_for_point(point: Point) -> WorkArea {
    #[allow(clippy::cast_possible_truncation)]
    let pt = POINT {
        x: point.x.round() as i32,
        y: point.y.round() as i32,
    };
    // SAFETY: `MonitorFromPoint` returns a valid `HMONITOR` handle for the nearest display.
    let monitor = unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) };
    // SAFETY: `MONITORINFO` is a plain POD struct valid when zeroed with `cbSize` populated.
    let mut info: MONITORINFO = unsafe { zeroed() };
    info.cbSize = u32::try_from(size_of::<MONITORINFO>()).unwrap_or(0);
    // SAFETY: `info` has valid `cbSize` and receives the monitor work area.
    let ok = unsafe { GetMonitorInfoW(monitor, &raw mut info) };
    if ok == 0 {
        return WorkArea::new(0.0, 0.0, 1920.0, 1040.0);
    }
    let rc = info.rcWork;
    WorkArea::new(
        f64::from(rc.left),
        f64::from(rc.top),
        f64::from(rc.right - rc.left),
        f64::from(rc.bottom - rc.top),
    )
}

/// Returns true if Windows user apps are configured to dark mode (`AppsUseLightTheme == 0`).
#[must_use]
pub fn is_system_dark_mode() -> bool {
    let subkey = to_wide(PERSONALIZE_REGISTRY_SUBKEY);
    let mut hkey: HKEY = null_mut();
    // SAFETY: Opening a well-known HKCU subkey read-only.
    let open = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            KEY_READ,
            &raw mut hkey,
        )
    };
    if open != 0 {
        return false;
    }
    let value_name = to_wide("AppsUseLightTheme");
    let mut reg_type: u32 = 0;
    let mut data: u32 = 1;
    let mut data_len = u32::try_from(size_of::<u32>()).unwrap_or(4);
    // SAFETY: `data` is a 4-byte aligned buffer matching `data_len`.
    let query = unsafe {
        RegQueryValueExW(
            hkey,
            value_name.as_ptr(),
            null_mut(),
            &raw mut reg_type,
            (&raw mut data).cast::<u8>(),
            &raw mut data_len,
        )
    };
    // SAFETY: `hkey` was opened by `RegOpenKeyExW` above.
    unsafe { RegCloseKey(hkey) };
    query == 0 && reg_type == REG_DWORD && data == 0
}

/// Returns whether `QuotaBar` is registered in `HKCU\...\Run` for login autostart.
#[must_use]
pub fn startup_enabled() -> bool {
    let subkey = to_wide(RUN_REGISTRY_SUBKEY);
    let mut hkey: HKEY = null_mut();
    // SAFETY: Opening HKCU Run key read-only.
    let open = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            KEY_READ,
            &raw mut hkey,
        )
    };
    if open != 0 {
        return false;
    }
    let name = to_wide(RUN_REGISTRY_VALUE);
    let mut reg_type: u32 = 0;
    let mut data_len: u32 = 0;
    // SAFETY: Querying value presence with null output buffer.
    let query = unsafe {
        RegQueryValueExW(
            hkey,
            name.as_ptr(),
            null_mut(),
            &raw mut reg_type,
            null_mut(),
            &raw mut data_len,
        )
    };
    // SAFETY: Closing key opened above.
    unsafe { RegCloseKey(hkey) };
    query == 0 && reg_type == REG_SZ && data_len > 0 && startup_approved()
}

fn startup_approved() -> bool {
    let key = to_wide(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run");
    let name = to_wide(RUN_REGISTRY_VALUE);
    let mut hkey = null_mut();
    // SAFETY: Open the current user's StartupApproved Run key for querying.
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, key.as_ptr(), 0, KEY_READ, &raw mut hkey) } != 0 {
        return true;
    }
    let mut data = [0u8; 12];
    let mut size = 12;
    let mut kind = 0;
    // SAFETY: The output buffer and length are writable and describe the same capacity.
    let result = unsafe {
        RegQueryValueExW(
            hkey,
            name.as_ptr(),
            null_mut(),
            &raw mut kind,
            data.as_mut_ptr(),
            &raw mut size,
        )
    };
    // SAFETY: Close the key opened by RegOpenKeyExW.
    unsafe { RegCloseKey(hkey) };
    result != 0 || kind != 3 || size < 4 || data[0] & 1 == 0
}

/// Sets or removes `QuotaBar`'s `HKCU\...\Run` login autostart entry.
#[must_use]
pub fn set_startup(enabled: bool, exe_path: &Path) -> bool {
    let subkey = to_wide(RUN_REGISTRY_SUBKEY);
    let mut hkey: HKEY = null_mut();
    // SAFETY: Creating/opening HKCU Run key with write permission.
    let open = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            null(),
            0,
            KEY_SET_VALUE,
            null(),
            &raw mut hkey,
            null_mut(),
        )
    };
    if open != 0 {
        return false;
    }
    let name = to_wide(RUN_REGISTRY_VALUE);
    let status = if enabled {
        let quoted = format!("\"{}\"", exe_path.display());
        let wide = to_wide(&quoted);
        let byte_len = u32::try_from(wide.len().saturating_mul(2)).unwrap_or(0);
        // SAFETY: `wide` is NUL-terminated UTF-16 with exact byte length `byte_len`.
        unsafe {
            RegSetValueExW(
                hkey,
                name.as_ptr(),
                0,
                REG_SZ,
                wide.as_ptr().cast::<u8>(),
                byte_len,
            )
        }
    } else {
        // SAFETY: Deleting value from opened HKCU Run key; ERROR_FILE_NOT_FOUND (2) is OK.
        let rc = unsafe { RegDeleteValueW(hkey, name.as_ptr()) };
        if rc == 2 { 0 } else { rc }
    };
    // SAFETY: Closing opened registry key.
    unsafe { RegCloseKey(hkey) };
    status == 0
}

/// Opens an `http://`, `https://`, or `ms-settings:notifications` URL via `ShellExecuteW`.
pub fn open_url(url: &str) {
    let trimmed = url.trim();
    let allowed = trimmed.starts_with("https://")
        || trimmed.starts_with("http://")
        || trimmed == "ms-settings:notifications";
    if !allowed {
        return;
    }
    let verb = to_wide("open");
    let target = to_wide(trimmed);
    // SAFETY: `verb` and `target` are valid NUL-terminated UTF-16 strings.
    let _ = unsafe {
        ShellExecuteW(
            null_mut(),
            verb.as_ptr(),
            target.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    };
}

/// Returns the local OS timezone offset from UTC.
#[must_use]
pub fn local_timezone_offset() -> TimeZoneOffset {
    // SAFETY: `TIME_ZONE_INFORMATION` is a plain POD struct valid when zeroed.
    let mut tzi: TIME_ZONE_INFORMATION = unsafe { zeroed() };
    // SAFETY: `tzi` is a valid writable `TIME_ZONE_INFORMATION`.
    let state = unsafe { GetTimeZoneInformation(&raw mut tzi) };
    let bias_minutes = match state {
        1 => tzi.Bias + tzi.StandardBias,
        2 => tzi.Bias + tzi.DaylightBias,
        _ => tzi.Bias,
    };
    // Windows `Bias` is `UTC - Local` in minutes; `TimeZoneOffset` uses `Local - UTC` in seconds.
    TimeZoneOffset::from_offset_secs(-bias_minutes.saturating_mul(60))
}

/// Returns the user's Windows UI locale identifier (e.g. `"zh-CN"`, `"en-US"`).
#[must_use]
pub fn system_locale_name() -> String {
    let mut buf = [0_u16; 85];
    // SAFETY: `buf` is an 85-char writable UTF-16 buffer matching `LOCALE_NAME_MAX_LENGTH`.
    let len = unsafe { GetUserDefaultLocaleName(buf.as_mut_ptr(), 85) };
    if len <= 0 {
        return "en-US".to_owned();
    }
    from_wide_slice(&buf)
}

/// Returns the Windows OS version string (`"10.0.22631"`) via `RtlGetVersion`.
#[must_use]
pub fn windows_os_version() -> String {
    // SAFETY: `OSVERSIONINFOW` is a plain POD struct valid when zeroed.
    let mut ver: OSVERSIONINFOW = unsafe { zeroed() };
    ver.dwOSVersionInfoSize = u32::try_from(size_of::<OSVERSIONINFOW>()).unwrap_or(0);
    // SAFETY: `ver` has valid `dwOSVersionInfoSize`.
    let status = unsafe { RtlGetVersion(&raw mut ver) };
    if status == 0 {
        format!(
            "{}.{}.{}",
            ver.dwMajorVersion, ver.dwMinorVersion, ver.dwBuildNumber
        )
    } else {
        "10.0.22000".to_owned()
    }
}

/// Returns available free bytes on the volume containing `path`.
#[must_use]
pub fn available_disk_space(path: &Path) -> Option<u64> {
    let wide = to_wide(&path.to_string_lossy());
    let mut free_available: u64 = 0;
    // SAFETY: `wide` is NUL-terminated and `free_available` is a valid output pointer.
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &raw mut free_available,
            null_mut(),
            null_mut(),
        )
    };
    if ok == 0 {
        // SAFETY: Querying thread-local last Win32 error after failed disk-space query.
        let _ = unsafe { GetLastError() };
        return None;
    }
    Some(free_available)
}
