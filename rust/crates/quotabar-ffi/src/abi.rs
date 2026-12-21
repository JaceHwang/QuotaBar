//! Exported `extern "C"` entrypoints for the macOS Swift/AppKit shell.
//!
//! This is the sole module in `quotabar-ffi` where `unsafe_code` is permitted.
//! Every exported function:
//! - validates all raw pointers for NULL before dereferencing;
//! - prevents Rust panics from unwinding across the C ABI via `catch_unwind`;
//! - isolates every single `unsafe` operation with an explicit `// SAFETY:` justification.

#![allow(clippy::missing_safety_doc)]

use std::ffi::{CStr, CString, c_char, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;
use std::sync::Arc;

use quotabar_runtime::{DownloadCancellation, EventCallback};

use crate::ABI_VERSION;
use crate::dispatch;
use crate::engines::{
    BarkDeliveryStoreHandle, DownloadCacheHandle, ExperienceEngineHandle, InstanceLockHandle,
    MessageCenterStoreHandle, PresentationStateHandle, ProtocolHandle, RuntimeClientHandle,
    WarningEngineHandle, err_json,
};

/// C function pointer invoked whenever [`QuotaBarRuntimeClient`] emits a JSON-encoded event.
pub type QuotaBarEventCallback =
    Option<unsafe extern "C" fn(event_json: *const c_char, user_data: *mut c_void)>;

/// Opaque C handle for [`InstanceLockHandle`].
pub type QuotaBarInstanceLock = InstanceLockHandle;
/// Opaque C handle for [`DownloadCacheHandle`].
pub type QuotaBarDownloadCache = DownloadCacheHandle;
/// Opaque C handle for [`ProtocolHandle`].
pub type QuotaBarProtocol = ProtocolHandle;
/// Opaque C handle for [`RuntimeClientHandle`].
pub type QuotaBarRuntimeClient = RuntimeClientHandle;
/// Opaque C handle for [`WarningEngineHandle`].
pub type QuotaBarWarningEngine = WarningEngineHandle;
/// Opaque C handle for [`ExperienceEngineHandle`].
pub type QuotaBarExperienceEngine = ExperienceEngineHandle;
/// Opaque C handle for [`PresentationStateHandle`].
pub type QuotaBarPresentationState = PresentationStateHandle;
/// Opaque C handle for [`MessageCenterStoreHandle`].
pub type QuotaBarMessageCenterStore = MessageCenterStoreHandle;
/// Opaque C handle for [`BarkDeliveryStoreHandle`].
pub type QuotaBarBarkDeliveryStore = BarkDeliveryStoreHandle;

struct SendableCallback {
    func: unsafe extern "C" fn(event_json: *const c_char, user_data: *mut c_void),
    user_data: usize,
}

impl SendableCallback {
    fn invoke(&self, json_str: &str) {
        let sanitized = json_str.replace('\0', "");
        if let Ok(cstr) = CString::new(sanitized) {
            let ptr = cstr.as_ptr();
            let user_data = self.user_data as *mut c_void;
            // SAFETY: The caller registered `self.func` and `user_data` for the lifetime of the
            // `QuotaBarRuntimeClient` handle and stops/frees the client before invalidating `user_data`.
            unsafe {
                (self.func)(ptr, user_data);
            }
        }
    }
}

/// Allocates a NUL-terminated C string that must be released with [`quotabar_ffi_string_free`].
fn into_c_string(text: &str) -> *mut c_char {
    let clean = text.replace('\0', "");
    match CString::new(clean) {
        Ok(cstr) => cstr.into_raw(),
        Err(_) => ptr::null_mut(),
    }
}

/// Writes an allocated error C string to `error_out` when non-null.
fn write_error_out(error_out: *mut *mut c_char, message: &str) {
    if !error_out.is_null() {
        let ptr = into_c_string(message);
        // SAFETY: Caller provided a non-null `error_out` pointer to a writable `*mut c_char`.
        unsafe {
            *error_out = ptr;
        }
    }
}

/// Converts a non-null C string pointer to an owned UTF-8 Rust `String`.
fn read_c_string(ptr: *const c_char) -> Result<String, &'static str> {
    if ptr.is_null() {
        return Err("Null string pointer passed across FFI");
    }
    // SAFETY: Caller guarantees `ptr` points to a valid NUL-terminated C string for this call.
    let cstr = unsafe { CStr::from_ptr(ptr) };
    cstr.to_str()
        .map(str::to_owned)
        .map_err(|_| "Invalid UTF-8 string passed across FFI")
}

/// Returns the current `quotabar-ffi` C-ABI contract version.
#[unsafe(no_mangle)]
pub extern "C" fn quotabar_ffi_abi_version() -> u32 {
    ABI_VERSION
}

/// Frees a C string previously returned by any `quotabar_ffi_*` function.
///
/// Passing `NULL` is a safe no-op.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quotabar_ffi_string_free(ptr: *mut c_char) {
    if ptr.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `ptr` was allocated by `CString::into_raw` inside this library and is freed once.
        let _owned = unsafe { CString::from_raw(ptr) };
    }));
}

/// Dispatches a stateless/store/HTTP JSON DTO command and returns an allocated JSON C string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quotabar_ffi_invoke(
    op: *const c_char,
    req_json: *const c_char,
) -> *mut c_char {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let op_str = match read_c_string(op) {
            Ok(s) => s,
            Err(msg) => return err_json("null_or_invalid_op", msg),
        };
        let req_str = if req_json.is_null() {
            "{}".to_owned()
        } else {
            match read_c_string(req_json) {
                Ok(s) => s,
                Err(msg) => return err_json("invalid_utf8", msg),
            }
        };
        dispatch::invoke(&op_str, &req_str)
    }));
    match result {
        Ok(json) => into_c_string(&json),
        Err(_) => into_c_string(&err_json("panic", "Rust panic trapped at FFI boundary")),
    }
}

/// Acquires an exclusive process lock at `path`, returning an opaque handle or `NULL` on failure.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quotabar_ffi_instance_lock_acquire(
    path: *const c_char,
    error_out: *mut *mut c_char,
) -> *mut QuotaBarInstanceLock {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let path_str = read_c_string(path).map_err(str::to_owned)?;
        InstanceLockHandle::acquire(&path_str)
    }));
    match result {
        Ok(Ok(handle)) => Box::into_raw(Box::new(handle)),
        Ok(Err(msg)) => {
            write_error_out(error_out, &msg);
            ptr::null_mut()
        }
        Err(_) => {
            write_error_out(error_out, "Rust panic trapped at FFI boundary");
            ptr::null_mut()
        }
    }
}

/// Releases and frees an opaque [`QuotaBarInstanceLock`] handle. Passing `NULL` is a safe no-op.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quotabar_ffi_instance_lock_free(handle: *mut QuotaBarInstanceLock) {
    if handle.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `handle` was created by `Box::into_raw` in `quotabar_ffi_instance_lock_acquire`.
        let _owned = unsafe { Box::from_raw(handle) };
    }));
}

/// Opens a download cache rooted at `root_path` and holds its exclusive `download.lock`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quotabar_ffi_download_cache_open(
    root_path: *const c_char,
    error_out: *mut *mut c_char,
) -> *mut QuotaBarDownloadCache {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let path_str = read_c_string(root_path).map_err(str::to_owned)?;
        DownloadCacheHandle::open(&path_str)
    }));
    match result {
        Ok(Ok(handle)) => Box::into_raw(Box::new(handle)),
        Ok(Err(msg)) => {
            write_error_out(error_out, &msg);
            ptr::null_mut()
        }
        Err(_) => {
            write_error_out(error_out, "Rust panic trapped at FFI boundary");
            ptr::null_mut()
        }
    }
}

/// Releases and frees an opaque [`QuotaBarDownloadCache`] handle. Passing `NULL` is a safe no-op.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quotabar_ffi_download_cache_free(handle: *mut QuotaBarDownloadCache) {
    if handle.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `handle` was created by `Box::into_raw` in `quotabar_ffi_download_cache_open`.
        let _owned = unsafe { Box::from_raw(handle) };
    }));
}

/// Creates a new transport-agnostic [`QuotaBarProtocol`] handle.
#[unsafe(no_mangle)]
pub extern "C" fn quotabar_ffi_protocol_new(tz_offset_secs: i32) -> *mut QuotaBarProtocol {
    let result = catch_unwind(AssertUnwindSafe(|| {
        Box::into_raw(Box::new(ProtocolHandle::new(tz_offset_secs)))
    }));
    result.unwrap_or(ptr::null_mut())
}

/// Steps a [`QuotaBarProtocol`] handle with a JSON command.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quotabar_ffi_protocol_step(
    handle: *mut QuotaBarProtocol,
    cmd_json: *const c_char,
) -> *mut c_char {
    let result = catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return err_json("null_handle", "Protocol handle is null");
        }
        let cmd = match read_c_string(cmd_json) {
            Ok(s) => s,
            Err(msg) => return err_json("invalid_request", msg),
        };
        // SAFETY: `handle` is non-null and points to a live `ProtocolHandle` owned by the caller.
        let proto = unsafe { &*handle };
        proto.step(&cmd)
    }));
    match result {
        Ok(json) => into_c_string(&json),
        Err(_) => into_c_string(&err_json("panic", "Rust panic trapped at FFI boundary")),
    }
}

/// Frees a [`QuotaBarProtocol`] handle. Passing `NULL` is a safe no-op.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quotabar_ffi_protocol_free(handle: *mut QuotaBarProtocol) {
    if handle.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `handle` was created by `Box::into_raw` in `quotabar_ffi_protocol_new`.
        let _owned = unsafe { Box::from_raw(handle) };
    }));
}

/// Creates a new supervised [`QuotaBarRuntimeClient`] handle from JSON configuration.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quotabar_ffi_runtime_new(
    config_json: *const c_char,
    callback: QuotaBarEventCallback,
    user_data: *mut c_void,
    error_out: *mut *mut c_char,
) -> *mut QuotaBarRuntimeClient {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let cfg = read_c_string(config_json).map_err(str::to_owned)?;
        let cb: Option<EventCallback> = callback.map(|func| {
            let sendable = SendableCallback {
                func,
                user_data: user_data as usize,
            };
            let arc: EventCallback = Arc::new(move |event| {
                if let Ok(json_str) = serde_json::to_string(&event) {
                    sendable.invoke(&json_str);
                }
            });
            arc
        });
        RuntimeClientHandle::new(&cfg, cb)
    }));
    match result {
        Ok(Ok(handle)) => Box::into_raw(Box::new(handle)),
        Ok(Err(msg)) => {
            write_error_out(error_out, &msg);
            ptr::null_mut()
        }
        Err(_) => {
            write_error_out(error_out, "Rust panic trapped at FFI boundary");
            ptr::null_mut()
        }
    }
}

/// Sends a JSON command to a [`QuotaBarRuntimeClient`] handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quotabar_ffi_runtime_command(
    handle: *mut QuotaBarRuntimeClient,
    cmd_json: *const c_char,
) -> *mut c_char {
    let result = catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return err_json("null_handle", "Runtime client handle is null");
        }
        let cmd = match read_c_string(cmd_json) {
            Ok(s) => s,
            Err(msg) => return err_json("invalid_request", msg),
        };
        // SAFETY: `handle` is non-null and points to a live `RuntimeClientHandle`.
        let client = unsafe { &*handle };
        client.command(&cmd)
    }));
    match result {
        Ok(json) => into_c_string(&json),
        Err(_) => into_c_string(&err_json("panic", "Rust panic trapped at FFI boundary")),
    }
}

/// Stops and frees a [`QuotaBarRuntimeClient`] handle. Passing `NULL` is a safe no-op.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quotabar_ffi_runtime_free(handle: *mut QuotaBarRuntimeClient) {
    if handle.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `handle` was created by `Box::into_raw` in `quotabar_ffi_runtime_new`.
        let _owned = unsafe { Box::from_raw(handle) };
    }));
}

/// Creates a new [`QuotaBarWarningEngine`] handle from optional JSON state.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quotabar_ffi_warning_new(
    state_json: *const c_char,
) -> *mut QuotaBarWarningEngine {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let initial = if state_json.is_null() {
            None
        } else {
            read_c_string(state_json).ok()
        };
        Box::into_raw(Box::new(WarningEngineHandle::new(initial.as_deref())))
    }));
    result.unwrap_or(ptr::null_mut())
}

/// Executes a JSON command against a [`QuotaBarWarningEngine`] handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quotabar_ffi_warning_step(
    handle: *mut QuotaBarWarningEngine,
    cmd_json: *const c_char,
) -> *mut c_char {
    let result = catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return err_json("null_handle", "Warning engine handle is null");
        }
        let cmd = match read_c_string(cmd_json) {
            Ok(s) => s,
            Err(msg) => return err_json("invalid_request", msg),
        };
        // SAFETY: `handle` is non-null and points to a live `WarningEngineHandle`.
        let engine = unsafe { &*handle };
        engine.step(&cmd)
    }));
    match result {
        Ok(json) => into_c_string(&json),
        Err(_) => into_c_string(&err_json("panic", "Rust panic trapped at FFI boundary")),
    }
}

/// Frees a [`QuotaBarWarningEngine`] handle. Passing `NULL` is a safe no-op.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quotabar_ffi_warning_free(handle: *mut QuotaBarWarningEngine) {
    if handle.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `handle` was created by `Box::into_raw` in `quotabar_ffi_warning_new`.
        let _owned = unsafe { Box::from_raw(handle) };
    }));
}

/// Creates a new [`QuotaBarExperienceEngine`] handle from optional JSON config.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quotabar_ffi_experience_new(
    config_json: *const c_char,
) -> *mut QuotaBarExperienceEngine {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let initial = if config_json.is_null() {
            None
        } else {
            read_c_string(config_json).ok()
        };
        Box::into_raw(Box::new(ExperienceEngineHandle::new(initial.as_deref())))
    }));
    result.unwrap_or(ptr::null_mut())
}

/// Executes a JSON command against a [`QuotaBarExperienceEngine`] handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quotabar_ffi_experience_step(
    handle: *mut QuotaBarExperienceEngine,
    cmd_json: *const c_char,
) -> *mut c_char {
    let result = catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return err_json("null_handle", "Experience engine handle is null");
        }
        let cmd = match read_c_string(cmd_json) {
            Ok(s) => s,
            Err(msg) => return err_json("invalid_request", msg),
        };
        // SAFETY: `handle` is non-null and points to a live `ExperienceEngineHandle`.
        let engine = unsafe { &*handle };
        engine.step(&cmd)
    }));
    match result {
        Ok(json) => into_c_string(&json),
        Err(_) => into_c_string(&err_json("panic", "Rust panic trapped at FFI boundary")),
    }
}

/// Frees a [`QuotaBarExperienceEngine`] handle. Passing `NULL` is a safe no-op.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quotabar_ffi_experience_free(handle: *mut QuotaBarExperienceEngine) {
    if handle.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `handle` was created by `Box::into_raw` in `quotabar_ffi_experience_new`.
        let _owned = unsafe { Box::from_raw(handle) };
    }));
}

/// Creates a new [`QuotaBarPresentationState`] handle.
#[unsafe(no_mangle)]
pub extern "C" fn quotabar_ffi_presentation_new() -> *mut QuotaBarPresentationState {
    let result = catch_unwind(AssertUnwindSafe(|| {
        Box::into_raw(Box::new(PresentationStateHandle::new()))
    }));
    result.unwrap_or(ptr::null_mut())
}

/// Executes a JSON command against a [`QuotaBarPresentationState`] handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quotabar_ffi_presentation_step(
    handle: *mut QuotaBarPresentationState,
    cmd_json: *const c_char,
) -> *mut c_char {
    let result = catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return err_json("null_handle", "Presentation state handle is null");
        }
        let cmd = match read_c_string(cmd_json) {
            Ok(s) => s,
            Err(msg) => return err_json("invalid_request", msg),
        };
        // SAFETY: `handle` is non-null and points to a live `PresentationStateHandle`.
        let state = unsafe { &*handle };
        state.step(&cmd)
    }));
    match result {
        Ok(json) => into_c_string(&json),
        Err(_) => into_c_string(&err_json("panic", "Rust panic trapped at FFI boundary")),
    }
}

/// Frees a [`QuotaBarPresentationState`] handle. Passing `NULL` is a safe no-op.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quotabar_ffi_presentation_free(handle: *mut QuotaBarPresentationState) {
    if handle.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `handle` was created by `Box::into_raw` in `quotabar_ffi_presentation_new`.
        let _owned = unsafe { Box::from_raw(handle) };
    }));
}

/// Opens a persistent [`QuotaBarMessageCenterStore`] handle at `path`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quotabar_ffi_message_center_open(
    path: *const c_char,
) -> *mut QuotaBarMessageCenterStore {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let path_str = read_c_string(path).ok()?;
        Some(Box::into_raw(Box::new(MessageCenterStoreHandle::open(
            &path_str,
        ))))
    }));
    result.ok().flatten().unwrap_or(ptr::null_mut())
}

/// Executes a JSON command against a [`QuotaBarMessageCenterStore`] handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quotabar_ffi_message_center_step(
    handle: *mut QuotaBarMessageCenterStore,
    cmd_json: *const c_char,
) -> *mut c_char {
    let result = catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return err_json("null_handle", "MessageCenterStore handle is null");
        }
        let cmd = match read_c_string(cmd_json) {
            Ok(s) => s,
            Err(msg) => return err_json("invalid_request", msg),
        };
        // SAFETY: `handle` is non-null and points to a live `MessageCenterStoreHandle`.
        let store = unsafe { &*handle };
        store.step(&cmd)
    }));
    match result {
        Ok(json) => into_c_string(&json),
        Err(_) => into_c_string(&err_json("panic", "Rust panic trapped at FFI boundary")),
    }
}

/// Frees a [`QuotaBarMessageCenterStore`] handle. Passing `NULL` is a safe no-op.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quotabar_ffi_message_center_free(handle: *mut QuotaBarMessageCenterStore) {
    if handle.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `handle` was created by `Box::into_raw` in `quotabar_ffi_message_center_open`.
        let _owned = unsafe { Box::from_raw(handle) };
    }));
}

/// Opens a persistent [`QuotaBarBarkDeliveryStore`] handle at `path`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quotabar_ffi_bark_delivery_open(
    path: *const c_char,
) -> *mut QuotaBarBarkDeliveryStore {
    let result = catch_unwind(AssertUnwindSafe(|| {
        let path_str = read_c_string(path).ok()?;
        Some(Box::into_raw(Box::new(BarkDeliveryStoreHandle::open(
            &path_str,
        ))))
    }));
    result.ok().flatten().unwrap_or(ptr::null_mut())
}

/// Executes a JSON command against a [`QuotaBarBarkDeliveryStore`] handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quotabar_ffi_bark_delivery_step(
    handle: *mut QuotaBarBarkDeliveryStore,
    cmd_json: *const c_char,
) -> *mut c_char {
    let result = catch_unwind(AssertUnwindSafe(|| {
        if handle.is_null() {
            return err_json("null_handle", "BarkDeliveryStore handle is null");
        }
        let cmd = match read_c_string(cmd_json) {
            Ok(s) => s,
            Err(msg) => return err_json("invalid_request", msg),
        };
        // SAFETY: `handle` is non-null and points to a live `BarkDeliveryStoreHandle`.
        let store = unsafe { &*handle };
        store.step(&cmd)
    }));
    match result {
        Ok(json) => into_c_string(&json),
        Err(_) => into_c_string(&err_json("panic", "Rust panic trapped at FFI boundary")),
    }
}

/// Frees a [`QuotaBarBarkDeliveryStore`] handle. Passing `NULL` is a safe no-op.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quotabar_ffi_bark_delivery_free(handle: *mut QuotaBarBarkDeliveryStore) {
    if handle.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: `handle` was created by `Box::into_raw` in `quotabar_ffi_bark_delivery_open`.
        let _owned = unsafe { Box::from_raw(handle) };
    }));
}

/// Opaque cancellation state shared by the download and its caller.
pub struct QuotaBarDownloadCancel(Arc<DownloadCancellation>);

/// Creates a cancellation handle.
#[unsafe(no_mangle)]
pub extern "C" fn quotabar_ffi_download_cancel_new() -> *mut QuotaBarDownloadCancel {
    catch_unwind(|| {
        Box::into_raw(Box::new(QuotaBarDownloadCancel(Arc::new(
            DownloadCancellation::default(),
        ))))
    })
    .unwrap_or(ptr::null_mut())
}

/// Signals cancellation. The handle must remain live throughout this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quotabar_ffi_download_cancel_trigger(
    handle: *const QuotaBarDownloadCancel,
) {
    let _ = catch_unwind(|| {
        // SAFETY: The caller keeps the non-null handle live.
        if let Some(handle) = unsafe { handle.as_ref() } {
            handle.0.cancel();
        }
    });
}

/// Frees the handle after all users finish.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quotabar_ffi_download_cancel_free(handle: *mut QuotaBarDownloadCancel) {
    if !handle.is_null() {
        let _ = catch_unwind(|| {
            // SAFETY: The caller transfers ownership exactly once.
            drop(unsafe { Box::from_raw(handle) });
        });
    }
}

/// Downloads an asset and synchronously invokes the optional progress callback.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn quotabar_ffi_download_asset(
    req_json: *const c_char,
    handle: *const QuotaBarDownloadCancel,
    progress: Option<unsafe extern "C" fn(u64, *mut c_void)>,
    user_data: *mut c_void,
) -> *mut c_char {
    let result = catch_unwind(|| {
        let request = match read_c_string(req_json) {
            Ok(request) => request,
            Err(error) => return err_json("invalid_request", error),
        };
        // SAFETY: A non-null handle is kept live by the caller.
        let flag = unsafe { handle.as_ref() }.map(|handle| Arc::clone(&handle.0));
        dispatch::download_asset(&request, flag.as_deref(), |received| {
            if let Some(progress) = progress {
                // SAFETY: The caller keeps the callback and context live for the download.
                unsafe { progress(received, user_data) };
            }
        })
    });
    into_c_string(
        &result.unwrap_or_else(|_| err_json("panic", "Rust panic trapped at FFI boundary")),
    )
}
