//! Windows Credential Manager (`CredReadW` / `CredWriteW` / `CredDeleteW`) for Bark Device Keys.
//!
//! Preserves exact 1.x compatibility:
//! - Target name: `"QuotaBar/Bark/DeviceKey"`
//! - Credential type: `CRED_TYPE_GENERIC (1)`
//! - Persist scope: `CRED_PERSIST_LOCAL_MACHINE (2)`
//! - `UserName`: `"QuotaBar"`
//! - Zeroizes sensitive byte buffers before releasing memory.

use std::ptr::{null_mut, write_volatile};

use quotabar_policy::BarkPayload;
use windows_sys::Win32::Foundation::{ERROR_NOT_FOUND, FILETIME, GetLastError};
use windows_sys::Win32::Security::Credentials::{
    CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree, CredReadW,
    CredWriteW,
};

use crate::paths::{BARK_CREDENTIAL_TARGET, BARK_CREDENTIAL_USER};
use crate::secrets::BarkSecretState;
use crate::win32::platform::to_wide;

/// Reads and validates the Bark Device Key from Windows Credential Manager.
#[must_use]
pub fn read_bark_key() -> BarkSecretState {
    let target = to_wide(BARK_CREDENTIAL_TARGET);
    let mut cred_ptr: *mut CREDENTIALW = null_mut();
    // SAFETY: `target` is NUL-terminated UTF-16 and `cred_ptr` receives an allocated `CREDENTIALW`.
    let ok = unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &raw mut cred_ptr) };
    if ok == 0 {
        // SAFETY: `GetLastError` reads the calling thread's last-error code.
        let err = unsafe { GetLastError() };
        return if err == ERROR_NOT_FOUND {
            BarkSecretState::Missing
        } else {
            BarkSecretState::Unavailable
        };
    }

    let result = if cred_ptr.is_null() {
        BarkSecretState::Unavailable
    } else {
        // SAFETY: `CredReadW` succeeded and returned a valid non-null `CREDENTIALW` pointer.
        let cred = unsafe { *cred_ptr };
        let blob_len = usize::try_from(cred.CredentialBlobSize).unwrap_or(0);
        if blob_len == 0 || blob_len > 1024 || cred.CredentialBlob.is_null() {
            BarkSecretState::Unavailable
        } else {
            // SAFETY: `CredentialBlob` points to `blob_len` valid bytes owned by `cred_ptr`.
            let raw = unsafe { std::slice::from_raw_parts(cred.CredentialBlob, blob_len) };
            let mut copy = raw.to_vec();
            let parsed = std::str::from_utf8(&copy)
                .ok()
                .filter(|s| BarkPayload::is_valid_device_key(s))
                .map_or(BarkSecretState::Unavailable, |s| {
                    BarkSecretState::Available(s.to_owned())
                });
            zeroize_bytes(&mut copy);
            parsed
        }
    };

    if !cred_ptr.is_null() {
        // SAFETY: `cred_ptr` was allocated by `CredReadW` and must be freed via `CredFree`.
        unsafe { CredFree(cred_ptr.cast()) };
    }
    result
}

/// Writes `key` to Windows Credential Manager under `"QuotaBar/Bark/DeviceKey"`.
#[must_use]
pub fn write_bark_key(key: &str) -> bool {
    if !BarkPayload::is_valid_device_key(key) {
        return false;
    }
    let mut target = to_wide(BARK_CREDENTIAL_TARGET);
    let mut user = to_wide(BARK_CREDENTIAL_USER);
    let mut blob = key.trim().as_bytes().to_vec();
    let blob_size = u32::try_from(blob.len()).unwrap_or(0);

    let cred = CREDENTIALW {
        Flags: 0,
        Type: CRED_TYPE_GENERIC,
        TargetName: target.as_mut_ptr(),
        Comment: null_mut(),
        LastWritten: FILETIME {
            dwLowDateTime: 0,
            dwHighDateTime: 0,
        },
        CredentialBlobSize: blob_size,
        CredentialBlob: blob.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        AttributeCount: 0,
        Attributes: null_mut(),
        TargetAlias: null_mut(),
        UserName: user.as_mut_ptr(),
    };

    // SAFETY: All pointers in `cred` remain valid for the duration of `CredWriteW`.
    let ok = unsafe { CredWriteW(&raw const cred, 0) };
    zeroize_bytes(&mut blob);
    ok != 0
}

/// Removes `"QuotaBar/Bark/DeviceKey"` from Windows Credential Manager.
#[must_use]
pub fn clear_bark_key() -> bool {
    let target = to_wide(BARK_CREDENTIAL_TARGET);
    // SAFETY: `target` is a valid NUL-terminated UTF-16 credential target name.
    let ok = unsafe { CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) };
    if ok != 0 {
        return true;
    }
    // SAFETY: Reading last error after failed `CredDeleteW`.
    let err = unsafe { GetLastError() };
    err == ERROR_NOT_FOUND
}

fn zeroize_bytes(buf: &mut [u8]) {
    for slot in buf.iter_mut() {
        // SAFETY: Volatile write to a valid mutable slice element prevents dead-store elimination.
        unsafe { write_volatile(slot, 0) };
    }
}
