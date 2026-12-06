//! Isolated Windows Win32 & COM FFI boundary for `quotabar-setup`.
//!
//! This is the sole module in the `quotabar-setup` binary where `unsafe` is permitted.
//! Every `unsafe` block executes at most one unsafe operation and carries a `// SAFETY:` comment.

use std::collections::{HashSet, VecDeque};
use std::ffi::{OsStr, OsString, c_void};
use std::mem::{size_of, zeroed};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::ptr::{null, null_mut};
use std::time::Duration;

use quotabar_updater::error::{UpdaterError, UpdaterResult};
use quotabar_updater::installer::process_identity_matches;
use quotabar_updater::package::paths_equal;
use quotabar_updater::transaction::{ChildProcessHandle, ParentProcessHandle, UpdateRuntime};
use windows_sys::Win32::Foundation::{
    BOOL, CloseHandle, ERROR_FILE_NOT_FOUND, ERROR_INSUFFICIENT_BUFFER, ERROR_INVALID_PARAMETER,
    ERROR_SUCCESS, GetLastError, HANDLE, INVALID_HANDLE_VALUE, RPC_E_CHANGED_MODE, WAIT_OBJECT_0,
    WAIT_TIMEOUT,
};
use windows_sys::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, SYNCHRONIZE};
use windows_sys::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, CoUninitialize,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE, REG_DWORD, REG_EXPAND_SZ, REG_SZ,
    RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW,
    RegSetValueExW,
};
use windows_sys::Win32::System::SystemInformation::{
    GetNativeSystemInfo, OSVERSIONINFOW, PROCESSOR_ARCHITECTURE_AMD64, SYSTEM_INFO,
};
use windows_sys::Win32::System::Threading::{
    EVENT_MODIFY_STATE, OpenEventW, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_TERMINATE, QueryFullProcessImageNameW, SetEvent, TerminateProcess, WaitForSingleObject,
};
use windows_sys::Win32::UI::Shell::{
    FOLDERID_LocalAppData, FOLDERID_Profile, FOLDERID_Programs, SHGetKnownFolderPath,
};
use windows_sys::core::{GUID, HRESULT, PCWSTR, PWSTR};

#[link(name = "ntdll")]
unsafe extern "system" {
    fn RtlGetVersion(lp_version_information: *mut OSVERSIONINFOW) -> i32;
}

const RUN_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const UNINSTALL_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\QuotaBar";
const SHUTDOWN_EVENT_NAME: &str = r"Local\QuotaBar.Shutdown";

/// Per-user Windows standard directory paths resolved via `SHGetKnownFolderPath`.
#[derive(Debug, Clone)]
pub struct WindowsKnownFolders {
    /// `%LOCALAPPDATA%`
    pub local_app_data: PathBuf,
    /// `%APPDATA%\Microsoft\Windows\Start Menu\Programs`
    pub start_menu_programs: PathBuf,
    /// `%USERPROFILE%`
    pub user_profile: PathBuf,
}

/// Returns true when running on Windows 11 (build >= 22000) x64.
#[must_use]
pub fn is_windows11_x64() -> bool {
    if !cfg!(target_arch = "x86_64") {
        return false;
    }
    // SAFETY: `OSVERSIONINFOW` is a plain C POD struct where all-zeros is valid prior to setting `dwOSVersionInfoSize`.
    let mut ver: OSVERSIONINFOW = unsafe { zeroed() };
    ver.dwOSVersionInfoSize = u32::try_from(size_of::<OSVERSIONINFOW>()).unwrap_or(0);
    // SAFETY: `ver` is initialized with `dwOSVersionInfoSize` and valid for writes by `RtlGetVersion`.
    let status = unsafe { RtlGetVersion(&raw mut ver) };
    if status != 0 || ver.dwBuildNumber < 22_000 {
        return false;
    }

    // SAFETY: `SYSTEM_INFO` is a plain C POD struct where all-zeros is valid prior to `GetNativeSystemInfo`.
    let mut sys: SYSTEM_INFO = unsafe { zeroed() };
    // SAFETY: `sys` is a valid mutable pointer to `SYSTEM_INFO`.
    unsafe { GetNativeSystemInfo(&raw mut sys) };
    // SAFETY: `Anonymous.Anonymous` is always the active view populated by `GetNativeSystemInfo`.
    let arch = unsafe { sys.Anonymous.Anonymous.wProcessorArchitecture };
    arch == PROCESSOR_ARCHITECTURE_AMD64
}

/// Resolves per-user `LocalAppData`, Start Menu `Programs`, and `UserProfile` folders.
///
/// # Errors
/// Returns [`UpdaterError`] if any known folder cannot be queried.
pub fn known_folders() -> UpdaterResult<WindowsKnownFolders> {
    Ok(WindowsKnownFolders {
        local_app_data: known_folder_path(&FOLDERID_LocalAppData)?,
        start_menu_programs: known_folder_path(&FOLDERID_Programs)?,
        user_profile: known_folder_path(&FOLDERID_Profile)?,
    })
}

fn known_folder_path(folder_id: &GUID) -> UpdaterResult<PathBuf> {
    let mut raw: PWSTR = null_mut();
    // SAFETY: `folder_id` is a valid `GUID`, `hToken` is null (current user), and `raw` receives a CoTaskMem-allocated UTF-16 string.
    let hr = unsafe { SHGetKnownFolderPath(folder_id, 0, null_mut(), &raw mut raw) };
    if hr < 0 || raw.is_null() {
        return Err(UpdaterError::with_hresult(
            "Failed to resolve Windows known folder",
            hr,
        ));
    }
    let path = read_wide_z_string(raw);
    // SAFETY: `raw` was allocated by `SHGetKnownFolderPath` and must be freed via `CoTaskMemFree`.
    unsafe { CoTaskMemFree(raw.cast()) };
    Ok(PathBuf::from(path))
}

fn read_wide_z_string(ptr: PCWSTR) -> OsString {
    let mut len = 0_usize;
    loop {
        // SAFETY: `ptr` points to a NUL-terminated UTF-16 buffer returned by Win32; `len` has not reached NUL.
        let elem_ptr = unsafe { ptr.add(len) };
        // SAFETY: `elem_ptr` is within the valid NUL-terminated UTF-16 buffer returned by Win32.
        let ch = unsafe { *elem_ptr };
        if ch == 0 {
            break;
        }
        len += 1;
    }
    // SAFETY: `ptr` is valid for `len` contiguous `u16` elements verified above.
    let slice = unsafe { std::slice::from_raw_parts(ptr, len) };
    OsString::from_wide(slice)
}

fn to_wide_null(text: &OsStr) -> Vec<u16> {
    text.encode_wide().chain(std::iter::once(0)).collect()
}

fn str_to_wide_null(text: &str) -> Vec<u16> {
    to_wide_null(OsStr::new(text))
}

fn last_win32_error(context: &str) -> UpdaterError {
    // SAFETY: `GetLastError` reads thread-local error state with no preconditions.
    let code = unsafe { GetLastError() };
    let code_i32 = i32::try_from(code).unwrap_or(1);
    UpdaterError::with_win32_error(format!("{context} (Win32 error {code})"), code_i32)
}

/// Returns free bytes available to the calling user on the volume containing `path`.
///
/// # Errors
/// Returns [`UpdaterError`] if `GetDiskFreeSpaceExW` fails.
pub fn available_disk_space(path: &Path) -> UpdaterResult<u64> {
    let wide = to_wide_null(path.as_os_str());
    let mut free_bytes = 0_u64;
    // SAFETY: `wide` is NUL-terminated UTF-16 and `free_bytes` is a valid mutable `u64` out-parameter.
    let ok =
        unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &raw mut free_bytes, null_mut(), null_mut()) };
    if ok == 0 {
        return Err(last_win32_error("GetDiskFreeSpaceExW failed"));
    }
    Ok(free_bytes)
}

struct RegKeyHandle(HKEY);

impl Drop for RegKeyHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `self.0` is an open registry key handle owned exclusively by `RegKeyHandle`.
            let _ = unsafe { RegCloseKey(self.0) };
        }
    }
}

fn open_hkcu_key(subkey: &str, access: u32) -> UpdaterResult<Option<RegKeyHandle>> {
    let wide = str_to_wide_null(subkey);
    let mut hkey: HKEY = null_mut();
    // SAFETY: `wide` is NUL-terminated UTF-16 and `hkey` receives the opened key handle on success.
    let status =
        unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, wide.as_ptr(), 0, access, &raw mut hkey) };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if status != ERROR_SUCCESS {
        return Err(UpdaterError::with_win32_error(
            format!("RegOpenKeyExW failed for {subkey} ({status})"),
            i32::try_from(status).unwrap_or(1),
        ));
    }
    Ok(Some(RegKeyHandle(hkey)))
}

fn create_hkcu_key(subkey: &str) -> UpdaterResult<RegKeyHandle> {
    let wide = str_to_wide_null(subkey);
    let mut hkey: HKEY = null_mut();
    // SAFETY: `wide` is NUL-terminated UTF-16, optional pointers are null, and `hkey` receives the key handle.
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            wide.as_ptr(),
            0,
            null(),
            0,
            KEY_SET_VALUE | KEY_READ,
            null(),
            &raw mut hkey,
            null_mut(),
        )
    };
    if status != ERROR_SUCCESS {
        return Err(UpdaterError::with_win32_error(
            format!("RegCreateKeyExW failed for {subkey} ({status})"),
            i32::try_from(status).unwrap_or(1),
        ));
    }
    Ok(RegKeyHandle(hkey))
}

fn query_reg_string(key: &RegKeyHandle, name: &str) -> UpdaterResult<Option<String>> {
    let wide_name = str_to_wide_null(name);
    let mut kind = 0_u32;
    let mut byte_len = 0_u32;
    // SAFETY: Querying size with null data buffer and valid `kind`/`byte_len` out-parameters.
    let status = unsafe {
        RegQueryValueExW(
            key.0,
            wide_name.as_ptr(),
            null(),
            &raw mut kind,
            null_mut(),
            &raw mut byte_len,
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if status != ERROR_SUCCESS {
        return Err(UpdaterError::with_win32_error(
            format!("RegQueryValueExW failed for {name} ({status})"),
            i32::try_from(status).unwrap_or(1),
        ));
    }
    if kind != REG_SZ && kind != REG_EXPAND_SZ {
        return Ok(None);
    }
    let mut buf = vec![0_u8; usize::try_from(byte_len).unwrap_or(0)];
    // SAFETY: `buf` is allocated to `byte_len` bytes as reported by the preceding query.
    let status2 = unsafe {
        RegQueryValueExW(
            key.0,
            wide_name.as_ptr(),
            null(),
            &raw mut kind,
            buf.as_mut_ptr(),
            &raw mut byte_len,
        )
    };
    if status2 != ERROR_SUCCESS {
        return Err(UpdaterError::with_win32_error(
            format!("RegQueryValueExW read failed for {name} ({status2})"),
            i32::try_from(status2).unwrap_or(1),
        ));
    }
    let actual_len = usize::try_from(byte_len).unwrap_or(0).min(buf.len());
    let mut units = Vec::with_capacity(actual_len / 2);
    for &[lo, hi] in buf[..actual_len].as_chunks::<2>().0 {
        units.push(u16::from_le_bytes([lo, hi]));
    }
    while units.last() == Some(&0) {
        units.pop();
    }
    Ok(Some(String::from_utf16_lossy(&units)))
}

fn set_reg_sz(key: &RegKeyHandle, name: &str, value: &str) -> UpdaterResult<()> {
    let wide_name = str_to_wide_null(name);
    let wide_val = str_to_wide_null(value);
    let byte_len = u32::try_from(wide_val.len() * 2)
        .map_err(|_| UpdaterError::io("Registry string too long"))?;
    // SAFETY: `wide_name` and `wide_val` are NUL-terminated UTF-16 buffers with exact byte length `byte_len`.
    let status = unsafe {
        RegSetValueExW(
            key.0,
            wide_name.as_ptr(),
            0,
            REG_SZ,
            wide_val.as_ptr().cast(),
            byte_len,
        )
    };
    if status != ERROR_SUCCESS {
        return Err(UpdaterError::with_win32_error(
            format!("RegSetValueExW failed for {name} ({status})"),
            i32::try_from(status).unwrap_or(1),
        ));
    }
    Ok(())
}

fn set_reg_dword(key: &RegKeyHandle, name: &str, value: u32) -> UpdaterResult<()> {
    let wide_name = str_to_wide_null(name);
    let bytes = value.to_le_bytes();
    // SAFETY: `bytes` is a 4-byte little-endian `REG_DWORD` value buffer.
    let status =
        unsafe { RegSetValueExW(key.0, wide_name.as_ptr(), 0, REG_DWORD, bytes.as_ptr(), 4) };
    if status != ERROR_SUCCESS {
        return Err(UpdaterError::with_win32_error(
            format!("RegSetValueExW DWORD failed for {name} ({status})"),
            i32::try_from(status).unwrap_or(1),
        ));
    }
    Ok(())
}

fn delete_reg_value(key: &RegKeyHandle, name: &str) -> UpdaterResult<()> {
    let wide_name = str_to_wide_null(name);
    // SAFETY: `key.0` is an open writable registry key and `wide_name` is NUL-terminated UTF-16.
    let status = unsafe { RegDeleteValueW(key.0, wide_name.as_ptr()) };
    if status == ERROR_SUCCESS || status == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    Err(UpdaterError::with_win32_error(
        format!("RegDeleteValueW failed for {name} ({status})"),
        i32::try_from(status).unwrap_or(1),
    ))
}

/// Reads a string value from `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
///
/// # Errors
/// Returns [`UpdaterError`] if the registry cannot be accessed.
pub fn read_run_value(name: &str) -> UpdaterResult<Option<String>> {
    let Some(key) = open_hkcu_key(RUN_SUBKEY, KEY_READ)? else {
        return Ok(None);
    };
    query_reg_string(&key, name)
}

/// Sets a string value under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
///
/// # Errors
/// Returns [`UpdaterError`] if the registry write fails.
pub fn set_run_value(name: &str, value: &str) -> UpdaterResult<()> {
    let key = create_hkcu_key(RUN_SUBKEY)?;
    set_reg_sz(&key, name, value)
}

/// Deletes a value under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` if present.
///
/// # Errors
/// Returns [`UpdaterError`] if deletion fails for a reason other than absence.
pub fn delete_run_value(name: &str) -> UpdaterResult<()> {
    let Some(key) = open_hkcu_key(RUN_SUBKEY, KEY_SET_VALUE)? else {
        return Ok(());
    };
    delete_reg_value(&key, name)
}

/// Writes the per-user Add/Remove Programs uninstall registration for `QuotaBar`.
///
/// # Errors
/// Returns [`UpdaterError`] if any registry write fails.
pub fn write_uninstall_registration(
    version: &str,
    install_dir: &Path,
    exe_path: &Path,
    uninstall_exe: &Path,
) -> UpdaterResult<()> {
    let key = create_hkcu_key(UNINSTALL_SUBKEY)?;
    let exe_str = exe_path.to_string_lossy();
    let dir_str = install_dir.to_string_lossy();
    let uninstall_cmd = format!("\"{}\" uninstall", uninstall_exe.to_string_lossy());

    set_reg_sz(&key, "DisplayName", "QuotaBar")?;
    set_reg_sz(&key, "DisplayVersion", version)?;
    set_reg_sz(&key, "Publisher", "JaceHwang")?;
    set_reg_sz(&key, "DisplayIcon", &exe_str)?;
    set_reg_sz(&key, "InstallLocation", &dir_str)?;
    set_reg_sz(&key, "UninstallString", &uninstall_cmd)?;
    set_reg_dword(&key, "NoModify", 1)?;
    set_reg_dword(&key, "NoRepair", 1)?;
    Ok(())
}

/// Removes the per-user Add/Remove Programs uninstall registration if present.
///
/// # Errors
/// Returns [`UpdaterError`] if deleting the registry tree fails for a reason other than absence.
pub fn delete_uninstall_registration() -> UpdaterResult<()> {
    let wide = str_to_wide_null(UNINSTALL_SUBKEY);
    // SAFETY: `wide` is a NUL-terminated UTF-16 subkey path under `HKEY_CURRENT_USER`.
    let status = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide.as_ptr()) };
    if status == ERROR_SUCCESS || status == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    Err(UpdaterError::with_win32_error(
        format!("RegDeleteTreeW failed ({status})"),
        i32::try_from(status).unwrap_or(1),
    ))
}

// --- COM Start Menu Shortcut (IShellLinkW + IPersistFile) ---

static CLSID_SHELL_LINK: GUID = GUID::from_u128(0x0002_1401_0000_0000_c000_0000_0000_0046);
static IID_ISHELL_LINK_W: GUID = GUID::from_u128(0x0002_14f9_0000_0000_c000_0000_0000_0046);
static IID_IPERSIST_FILE: GUID = GUID::from_u128(0x0000_010b_0000_0000_c000_0000_0000_0046);

// COM ABI vtable layouts include unused slots required to preserve exact method offsets.
#[allow(dead_code)]
#[repr(C)]
struct IUnknownVtbl {
    query_interface:
        unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
    release: unsafe extern "system" fn(*mut c_void) -> u32,
}

#[allow(dead_code)]
#[repr(C)]
struct IShellLinkWVtbl {
    base: IUnknownVtbl,
    get_path: *const c_void,
    get_id_list: *const c_void,
    set_id_list: *const c_void,
    get_description: *const c_void,
    set_description: unsafe extern "system" fn(*mut c_void, PCWSTR) -> HRESULT,
    get_working_directory: *const c_void,
    set_working_directory: unsafe extern "system" fn(*mut c_void, PCWSTR) -> HRESULT,
    get_arguments: *const c_void,
    set_arguments: *const c_void,
    get_hotkey: *const c_void,
    set_hotkey: *const c_void,
    get_show_cmd: *const c_void,
    set_show_cmd: *const c_void,
    get_icon_location: *const c_void,
    set_icon_location: unsafe extern "system" fn(*mut c_void, PCWSTR, i32) -> HRESULT,
    set_relative_path: *const c_void,
    resolve: *const c_void,
    set_path: unsafe extern "system" fn(*mut c_void, PCWSTR) -> HRESULT,
}

#[allow(dead_code)]
#[repr(C)]
struct IPersistFileVtbl {
    base: IUnknownVtbl,
    get_class_id: *const c_void,
    is_dirty: *const c_void,
    load: *const c_void,
    save: unsafe extern "system" fn(*mut c_void, PCWSTR, BOOL) -> HRESULT,
    save_completed: *const c_void,
    get_cur_file: *const c_void,
}

struct ComGuard {
    should_uninit: bool,
}

impl ComGuard {
    fn init() -> UpdaterResult<Self> {
        let flags = u32::try_from(COINIT_APARTMENTTHREADED).unwrap_or(2);
        // SAFETY: Initializing COM on the current thread with apartment-threaded concurrency model.
        let hr = unsafe { CoInitializeEx(null(), flags) };
        if hr >= 0 {
            Ok(Self {
                should_uninit: true,
            })
        } else if hr == RPC_E_CHANGED_MODE {
            Ok(Self {
                should_uninit: false,
            })
        } else {
            Err(UpdaterError::with_hresult("CoInitializeEx failed", hr))
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            // SAFETY: Matches a successful `CoInitializeEx` on this thread.
            unsafe { CoUninitialize() };
        }
    }
}

struct ComObject(*mut c_void);

impl ComObject {
    fn vtbl_ptr<T>(&self) -> *const T {
        let ptr_to_vtbl = self.0.cast::<*const T>();
        // SAFETY: Every valid COM interface pointer starts with a non-null vtable pointer.
        unsafe { *ptr_to_vtbl }
    }
}

impl Drop for ComObject {
    fn drop(&mut self) {
        if !self.0.is_null() {
            let vtbl_ptr = self.vtbl_ptr::<IUnknownVtbl>();
            // SAFETY: `vtbl_ptr` points to the COM interface's `IUnknownVtbl`.
            let release = unsafe { (*vtbl_ptr).release };
            // SAFETY: Releases the COM reference owned by `ComObject`.
            let _ = unsafe { release(self.0) };
        }
    }
}

/// Creates a standard Windows `.lnk` Start Menu shortcut via `IShellLinkW` and `IPersistFile`.
///
/// # Errors
/// Returns [`UpdaterError`] if COM initialization, shortcut configuration, or saving fails.
pub fn create_shortcut(
    shortcut_path: &Path,
    target_exe: &Path,
    working_dir: &Path,
    description: &str,
) -> UpdaterResult<()> {
    let _com = ComGuard::init()?;
    let mut raw_link: *mut c_void = null_mut();
    // SAFETY: Creates an in-process `CLSID_ShellLink` COM object requesting `IID_IShellLinkW`.
    let hr = unsafe {
        CoCreateInstance(
            &raw const CLSID_SHELL_LINK,
            null_mut(),
            CLSCTX_INPROC_SERVER,
            &raw const IID_ISHELL_LINK_W,
            &raw mut raw_link,
        )
    };
    if hr < 0 || raw_link.is_null() {
        return Err(UpdaterError::with_hresult(
            "Windows shortcut service unavailable",
            hr,
        ));
    }
    let link = ComObject(raw_link);
    let link_vtbl = link.vtbl_ptr::<IShellLinkWVtbl>();

    let wide_exe = to_wide_null(target_exe.as_os_str());
    let wide_dir = to_wide_null(working_dir.as_os_str());
    let wide_desc = str_to_wide_null(description);
    let wide_lnk = to_wide_null(shortcut_path.as_os_str());

    // SAFETY: `link_vtbl` points to a valid `IShellLinkWVtbl`.
    let set_path = unsafe { (*link_vtbl).set_path };
    // SAFETY: Invoking `IShellLinkW::SetPath` with a valid COM pointer and NUL-terminated UTF-16 path.
    let hr_path = unsafe { set_path(link.0, wide_exe.as_ptr()) };
    check_hr(hr_path, "SetPath")?;

    // SAFETY: `link_vtbl` points to a valid `IShellLinkWVtbl`.
    let set_dir = unsafe { (*link_vtbl).set_working_directory };
    // SAFETY: Invoking `IShellLinkW::SetWorkingDirectory` with a valid COM pointer and NUL-terminated UTF-16 dir.
    let hr_dir = unsafe { set_dir(link.0, wide_dir.as_ptr()) };
    check_hr(hr_dir, "SetWorkingDirectory")?;

    // SAFETY: `link_vtbl` points to a valid `IShellLinkWVtbl`.
    let set_desc = unsafe { (*link_vtbl).set_description };
    // SAFETY: Invoking `IShellLinkW::SetDescription` with a valid COM pointer and NUL-terminated UTF-16 text.
    let hr_desc = unsafe { set_desc(link.0, wide_desc.as_ptr()) };
    check_hr(hr_desc, "SetDescription")?;

    // SAFETY: `link_vtbl` points to a valid `IShellLinkWVtbl`.
    let set_icon = unsafe { (*link_vtbl).set_icon_location };
    // SAFETY: Invoking `IShellLinkW::SetIconLocation` with icon index 0 and NUL-terminated UTF-16 path.
    let hr_icon = unsafe { set_icon(link.0, wide_exe.as_ptr(), 0) };
    check_hr(hr_icon, "SetIconLocation")?;

    // SAFETY: `link_vtbl` points to a valid `IShellLinkWVtbl` whose base is `IUnknownVtbl`.
    let qi = unsafe { (*link_vtbl).base.query_interface };
    let mut raw_pf: *mut c_void = null_mut();
    // SAFETY: Querying `IID_IPersistFile` from the valid `IShellLinkW` COM object.
    let hr_qi = unsafe { qi(link.0, &raw const IID_IPERSIST_FILE, &raw mut raw_pf) };
    check_hr(hr_qi, "QueryInterface(IPersistFile)")?;
    if raw_pf.is_null() {
        return Err(UpdaterError::io("IPersistFile interface unavailable"));
    }
    let persist = ComObject(raw_pf);
    let pf_vtbl = persist.vtbl_ptr::<IPersistFileVtbl>();
    // SAFETY: `pf_vtbl` points to a valid `IPersistFileVtbl`.
    let save = unsafe { (*pf_vtbl).save };
    // SAFETY: Invoking `IPersistFile::Save` with a NUL-terminated UTF-16 path and `fRemember = TRUE (1)`.
    let hr_save = unsafe { save(persist.0, wide_lnk.as_ptr(), 1) };
    check_hr(hr_save, "IPersistFile::Save")?;
    Ok(())
}

fn check_hr(hr: HRESULT, op: &str) -> UpdaterResult<()> {
    if hr < 0 {
        Err(UpdaterError::with_hresult(format!("{op} failed"), hr))
    } else {
        Ok(())
    }
}

// --- Win32 Process Management ---

struct WinHandle(HANDLE);

impl WinHandle {
    fn is_valid(&self) -> bool {
        !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE
    }
}

impl Drop for WinHandle {
    fn drop(&mut self) {
        if self.is_valid() {
            // SAFETY: `self.0` is a valid kernel handle exclusively owned by `WinHandle`.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

#[derive(Debug, Clone)]
struct ProcessEntry {
    pid: u32,
    parent_pid: u32,
    exe_name: String,
}

fn snapshot_processes() -> UpdaterResult<Vec<ProcessEntry>> {
    // SAFETY: Creating a system-wide process snapshot via ToolHelp32.
    let raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    let snap = WinHandle(raw);
    if !snap.is_valid() {
        return Err(last_win32_error("CreateToolhelp32Snapshot failed"));
    }

    // SAFETY: `PROCESSENTRY32W` is a plain C POD struct where all-zeros is valid before setting `dwSize`.
    let mut entry: PROCESSENTRY32W = unsafe { zeroed() };
    entry.dwSize = u32::try_from(size_of::<PROCESSENTRY32W>()).unwrap_or(0);

    let mut list = Vec::new();
    // SAFETY: `snap.0` is a valid snapshot handle and `entry.dwSize` is initialized.
    let mut has_row = unsafe { Process32FirstW(snap.0, &raw mut entry) };
    while has_row != 0 {
        let name_len = entry
            .szExeFile
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(entry.szExeFile.len());
        let exe_name = String::from_utf16_lossy(&entry.szExeFile[..name_len]);
        list.push(ProcessEntry {
            pid: entry.th32ProcessID,
            parent_pid: entry.th32ParentProcessID,
            exe_name,
        });
        // SAFETY: `snap.0` is a valid snapshot handle and `entry` is a valid `PROCESSENTRY32W`.
        has_row = unsafe { Process32NextW(snap.0, &raw mut entry) };
    }
    Ok(list)
}

fn open_process_handle(pid: u32, access: u32) -> UpdaterResult<Option<WinHandle>> {
    // SAFETY: Opening process `pid` with requested access rights and non-inheritable handle.
    let raw = unsafe { OpenProcess(access, 0, pid) };
    if raw.is_null() {
        // SAFETY: `GetLastError` reads thread-local Win32 error state.
        let err = unsafe { GetLastError() };
        if err == ERROR_INVALID_PARAMETER {
            return Ok(None);
        }
        return Err(UpdaterError::with_win32_error(
            format!("OpenProcess failed for PID {pid} ({err})"),
            i32::try_from(err).unwrap_or(1),
        ));
    }
    Ok(Some(WinHandle(raw)))
}

fn query_image_path(handle: HANDLE) -> UpdaterResult<Option<PathBuf>> {
    let mut cap = 1024_usize;
    loop {
        let mut buf = vec![0_u16; cap];
        let mut len = u32::try_from(buf.len()).unwrap_or(u32::MAX);
        // SAFETY: `handle` is a valid process handle and `buf` has capacity `len` UTF-16 code units.
        let ok = unsafe { QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &raw mut len) };
        if ok != 0 {
            let actual = usize::try_from(len).unwrap_or(0).min(buf.len());
            return Ok(Some(PathBuf::from(OsString::from_wide(&buf[..actual]))));
        }
        // SAFETY: Reading thread-local Win32 error state immediately after failed API call.
        let err = unsafe { GetLastError() };
        if err == ERROR_INSUFFICIENT_BUFFER && cap < 32_768 {
            cap *= 2;
            continue;
        }
        return Err(UpdaterError::with_win32_error(
            format!("QueryFullProcessImageNameW failed ({err})"),
            i32::try_from(err).unwrap_or(1),
        ));
    }
}

fn wait_handle_ms(handle: HANDLE, timeout_ms: u32) -> UpdaterResult<bool> {
    // SAFETY: `handle` is a valid waitable process handle.
    let res = unsafe { WaitForSingleObject(handle, timeout_ms) };
    if res == WAIT_OBJECT_0 {
        Ok(true)
    } else if res == WAIT_TIMEOUT {
        Ok(false)
    } else {
        Err(last_win32_error("WaitForSingleObject failed"))
    }
}

fn signal_shutdown_event() {
    let wide = str_to_wide_null(SHUTDOWN_EVENT_NAME);
    // SAFETY: Opening a named Win32 event with `EVENT_MODIFY_STATE` right.
    let raw = unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, wide.as_ptr()) };
    let handle = WinHandle(raw);
    if handle.is_valid() {
        // SAFETY: `handle.0` is a valid event handle opened with `EVENT_MODIFY_STATE`.
        let _ = unsafe { SetEvent(handle.0) };
    }
}

fn kill_tree_by_pid_and_handle(root_pid: u32, root_handle: HANDLE) {
    if let Ok(all) = snapshot_processes() {
        let mut descendants = Vec::new();
        let mut seen = HashSet::new();
        let mut queue = VecDeque::new();
        seen.insert(root_pid);
        queue.push_back(root_pid);
        while let Some(parent) = queue.pop_front() {
            for proc_entry in &all {
                if proc_entry.parent_pid == parent && seen.insert(proc_entry.pid) {
                    descendants.push(proc_entry.pid);
                    queue.push_back(proc_entry.pid);
                }
            }
        }
        for child_pid in descendants.into_iter().rev() {
            if let Ok(Some(child_handle)) = open_process_handle(child_pid, PROCESS_TERMINATE) {
                // SAFETY: `child_handle.0` is a valid process handle opened with `PROCESS_TERMINATE`.
                let _ = unsafe { TerminateProcess(child_handle.0, 1) };
            }
        }
    }
    // SAFETY: `root_handle` is a valid process handle opened with `PROCESS_TERMINATE`.
    let _ = unsafe { TerminateProcess(root_handle, 1) };
}

/// Signals and stops all running `QuotaBar.exe` instances whose image path matches `expected_exe`.
///
/// # Errors
/// Returns [`UpdaterError`] if a live candidate cannot be identified safely or refuses to exit.
pub fn stop_owned_application(expected_exe: &Path) -> UpdaterResult<()> {
    let entries = snapshot_processes()?;
    let self_pid = std::process::id();
    for entry in entries {
        if entry.pid == self_pid || !entry.exe_name.eq_ignore_ascii_case("QuotaBar.exe") {
            continue;
        }
        let Some(handle) = open_process_handle(
            entry.pid,
            PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZE | PROCESS_TERMINATE,
        )?
        else {
            continue;
        };
        let matches = process_identity_matches(
            || match query_image_path(handle.0) {
                Ok(path) => Ok(path),
                Err(err)
                    if err.os_error() == Some(31)
                        && wait_handle_ms(handle.0, 1000).unwrap_or(false) =>
                {
                    Ok(None)
                }
                Err(err) => Err(err),
            },
            || wait_handle_ms(handle.0, 1000).unwrap_or(false),
            expected_exe,
        )?;
        if !matches {
            continue;
        }
        signal_shutdown_event();
        if !wait_handle_ms(handle.0, 6000)? {
            kill_tree_by_pid_and_handle(entry.pid, handle.0);
            if !wait_handle_ms(handle.0, 6000)? {
                return Err(UpdaterError::io("Installed application did not stop"));
            }
        }
    }
    Ok(())
}

/// Returns true if any running `CodexUsageSidebar.Windows.exe` matches `legacy_exe`.
///
/// # Errors
/// Returns [`UpdaterError`] if process enumeration fails.
pub fn is_legacy_running(legacy_exe: &Path) -> UpdaterResult<bool> {
    for entry in snapshot_processes()? {
        if !entry
            .exe_name
            .eq_ignore_ascii_case("CodexUsageSidebar.Windows.exe")
        {
            continue;
        }
        if let Ok(Some(handle)) = open_process_handle(entry.pid, PROCESS_QUERY_LIMITED_INFORMATION)
            && let Ok(Some(path)) = query_image_path(handle.0)
            && paths_equal(&path, legacy_exe)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Stops all running `CodexUsageSidebar.Windows.exe` processes matching `legacy_exe`.
///
/// # Errors
/// Returns [`UpdaterError`] if a matching legacy process fails to terminate within 6 seconds.
pub fn stop_legacy_processes(legacy_exe: &Path) -> UpdaterResult<()> {
    for entry in snapshot_processes()? {
        if !entry
            .exe_name
            .eq_ignore_ascii_case("CodexUsageSidebar.Windows.exe")
        {
            continue;
        }
        let Some(handle) = open_process_handle(
            entry.pid,
            PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZE | PROCESS_TERMINATE,
        )?
        else {
            continue;
        };
        let Ok(Some(path)) = query_image_path(handle.0) else {
            continue;
        };
        if !paths_equal(&path, legacy_exe) {
            continue;
        }
        kill_tree_by_pid_and_handle(entry.pid, handle.0);
        if !wait_handle_ms(handle.0, 6000)? {
            return Err(UpdaterError::io("Legacy managed application did not stop"));
        }
    }
    Ok(())
}

/// Verified Windows parent process handle.
pub struct WinParentProcess(WinHandle);

impl ParentProcessHandle for WinParentProcess {
    fn wait_for_exit(&mut self, timeout: Duration) -> UpdaterResult<bool> {
        let ms = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX);
        wait_handle_ms(self.0.0, ms)
    }
}

/// Spawned Windows child process handle with tree termination.
pub struct WinChildProcess(Child);

impl ChildProcessHandle for WinChildProcess {
    fn has_exited(&mut self) -> UpdaterResult<bool> {
        Ok(self.0.try_wait()?.is_some())
    }

    fn wait_for_exit(&mut self, timeout: Duration) -> UpdaterResult<bool> {
        let ms = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX);
        let raw = self.0.as_raw_handle().cast::<c_void>();
        let exited = wait_handle_ms(raw, ms)?;
        if exited {
            let _ = self.0.try_wait();
        }
        Ok(exited)
    }

    fn kill_tree_and_wait(&mut self, timeout: Duration) {
        let raw = self.0.as_raw_handle().cast::<c_void>();
        kill_tree_by_pid_and_handle(self.0.id(), raw);
        let ms = u32::try_from(timeout.as_millis()).unwrap_or(6000);
        let _ = wait_handle_ms(raw, ms);
        let _ = self.0.try_wait();
    }
}

/// Concrete Windows runtime implementing [`UpdateRuntime`].
#[derive(Debug, Default)]
pub struct WindowsUpdateRuntime;

impl UpdateRuntime for WindowsUpdateRuntime {
    type Parent = WinParentProcess;
    type Child = WinChildProcess;

    fn available_disk_space(&self, path: &Path) -> UpdaterResult<u64> {
        available_disk_space(path)
    }

    fn open_verified_parent(
        &mut self,
        pid: u32,
        expected_exe: &Path,
    ) -> UpdaterResult<Self::Parent> {
        let handle = open_process_handle(pid, PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZE)?
            .ok_or_else(|| UpdaterError::io("Parent process is not running"))?;
        let actual =
            query_image_path(handle.0)?.ok_or_else(|| UpdaterError::io("Unexpected parent"))?;
        if !paths_equal(&actual, expected_exe) {
            return Err(UpdaterError::io("Unexpected parent"));
        }
        Ok(WinParentProcess(handle))
    }

    fn spawn_health_checked(
        &mut self,
        exe: &Path,
        working_dir: &Path,
        args: &[String],
    ) -> UpdaterResult<Self::Child> {
        let child = Command::new(exe)
            .current_dir(working_dir)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|err| UpdaterError::io(format!("Updated app did not launch: {err}")))?;
        Ok(WinChildProcess(child))
    }

    fn launch_detached(
        &mut self,
        exe: &Path,
        working_dir: &Path,
        args: &[String],
    ) -> UpdaterResult<()> {
        let _child = Command::new(exe)
            .current_dir(working_dir)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        Ok(())
    }
}
