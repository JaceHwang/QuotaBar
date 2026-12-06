//! Binary entrypoint for the native Windows `QuotaBar` shell.

#[cfg(windows)]
fn main() {
    let _status = quotabar_win::win32::shell_status();
}

#[cfg(not(windows))]
fn main() {
    let _summary = quotabar_win::wired_contract_summary();
}
