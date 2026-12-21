# QuotaBar architecture

Updated: 2026-12-21.

QuotaBar uses a shared Rust core (`rust/crates/`) paired with thin native desktop frontends on macOS and Windows:

- **`rust/crates/`** (pinned toolchain in `rust/rust-toolchain.toml`, Rust `1.100.1`, zero `tokio`):
  - `quotabar-model`: domain types, quota/token/account decoders, trilingual localization, color scale, countdown/detail formatting, and layout/interaction geometry.
  - `quotabar-policy`: pure engines for refresh backoff, dynamic low-quota warnings, 5×3 notification matrix & migration, message-center rules, experience/Bank expiry tracking, Bark payload/response classification, update feed/trusted release verification, and Beta consent.
  - `quotabar-store`: backward-compatible local persistence (`CodexUsageSidebar` on macOS, `%LOCALAPPDATA%\QuotaBar` on Windows), atomic writes with guarded Windows `ERROR_INVALID_HANDLE` (`0x80070006`) recovery, single-instance lock, and verified update download cache.
  - `quotabar-runtime`: stdio JSON-RPC client for the bundled official `codex 0.144.1 app-server`, process-tree lifecycle management (Unix process group / Windows Job Object), and restricted synchronous HTTPS client (`ureq` + native OS TLS).
  - `quotabar-updater`: shared update package verification (native PE `RT_VERSION` + 1.x `QuotaBar.dll` compatibility stub), staging, and Windows `setup/QuotaBar.Setup.exe` transaction helper.
  - `quotabar-ffi`: stable hand-written C ABI static library (`libquotabar_ffi.a`) bridging the shared Rust core into macOS Swift.
  - `quotabar-win`: pure Rust + `windows-sys` native Win32 desktop client (`QuotaBar.exe`, zero `.NET` runtime dependency) with `Shell_NotifyIconW` tray, layered DIB floating pill, attached detail card, character bubbles, virtual `SysListView32` message center, 5-page settings, and Windows Credential Manager / registry login-item integration.
- **`native/Sources/`** (macOS Swift 6 / AppKit):
  - `CQuotaBarFFI`: C header and modulemap synced byte-for-byte with `rust/crates/quotabar-ffi/include/`.
  - `QuotaUpdaterCore`: pure Swift updater core with zero `CQuotaBarFFI` linkage, keeping `QuotaBarUpdater` compact.
  - `QuotaCore`: thin Swift bridge (`RustFFIBridge.swift`) and `@_exported import QuotaUpdaterCore` compatibility facade.
  - `QuotaBarUpdater`: standalone macOS update transaction helper (`Contents/Helpers/QuotaBarUpdater`).
  - `CodexQuota`: AppKit menu bar, floating button, shared detail panel, 5-page settings, unified message center, startup registration, and application lifetime.
- **`contracts/`**: sanitized cross-platform JSON fixtures verified by Rust and Swift contract tests.

The app launches only bundled official Codex 0.144.1 over stdio. Official browser login keeps credentials in isolated `CodexHome`; no desktop credentials are copied. The `CodexUsageSidebar` data directory and `com.jace.codex-quota` bundle ID on macOS (and `%LOCALAPPDATA%\QuotaBar` on Windows) stay stable across the QuotaBar rename and v2 Rust architecture cutover.

## UI and state

- `StandaloneCoordinator`: runtime ownership, refresh, menu actions, native settings and lifecycle.
- `FloatingQuotaButton`: nonactivating 30pt panel, original quota typography/icon, click/drag separation, saved position and visible-screen recovery.
- `QuotaDetailInteractionState`: hover, click pinning, hover suppression and independent lock semantics. Switching from menu bar to floating details clears the other entry's display state; unlocking restarts pointer tracking.
- `StatusItemDisplay`: persisted quota/icon choice. Quota uses the centered two-line template image; icon uses an 18pt transparent vector template tinted by macOS.
- `QuotaDetailPanel`: shared native details; the active entry determines its anchor. Locking does not prevent the app from exiting.

The menu bar context menu owns the checked floating visibility option. Settings owns menu bar quota/icon mode. Their defaults are enabled and their preference keys are independent. Position recovery handles negative work-area coordinates and removed screens without host-window discovery.

No Accessibility authorization/scanning, host title-bar positioning or desktop-app theme reading is used. Mouse monitoring handles card dismissal; no global keyboard monitor is installed. Closing settings leaves the app running; Quit stops the owned runtime and hides panels.

## Installation and release

The macOS transaction installer targets `/Applications/QuotaBar.app`, detects legacy user-directory `QuotaBar.app` / `Codex Quota.app`, stages verified bundles, and records original paths before activation. Failure recovery restores the previous path and login startup; subsequent rollback/uninstall re-resolves the active path. Account data and preferences are preserved.

The Windows standalone package installs per-user to `%LOCALAPPDATA%\Programs\QuotaBar` via `setup/QuotaBar.Setup.exe` (`quotabar-updater`), shipping native `QuotaBar.exe`, `runtime/codex.exe`, and a ~1 KiB pure-metadata `QuotaBar.dll` compatibility stub so existing `<= v1.7.0` `.NET` clients can upgrade in-app to the zero-`.NET` Rust/Win32 build without manual intervention. Tray quota appears in the tooltip alongside the draggable floating pill.

Builds contain application icons, runtime licenses, provenance and source snapshots. Releases require a clean checkout at the exact Release Please tag, dual-platform CI verification for that exact commit, and immutable asset verification. Published assets are never overwritten.

## Bark mobile delivery

Valid reminder producers keep their existing recovery confirmation, Bank freshness/stage and update policy rules. `AppNotificationRouter` splits valid events into independent desktop and mobile channels before checking desktop presentation mode. A separate semantic receipt permits a first desktop display or Bark service acceptance to acknowledge the original event once; it never consumes the other channel or desktop unread state.

`BarkNotificationController` owns a bounded serial queue, configuration generation and cancellation. Core payload and receipt types share sanitized cross-platform fixtures under `contracts/bark/`. Mobile attempt receipts are atomically persisted before HTTP to avoid automatic replay after a crash; acceptance is recorded separately. Recovery/account cancellation excludes account-independent software updates. Explicit update snooze captures a new reminder generation; ordinary channel/config changes cannot create one.

Native secure stores use Keychain or current-user Credential Manager behind injectable interfaces. Native HTTP adapters use the fixed official Bark HTTPS endpoint, prohibit redirects, limit payload/response size and time out without automatic retries. The fifth settings page exposes explicit save/clear/test and sanitized status, preserving existing update navigation. See the [approved design](superpowers/specs/2026-10-23-bark-mobile-push-design.md), [implementation plan](superpowers/plans/2026-10-23-bark-mobile-push.md) and [privacy](PRIVACY.md).
