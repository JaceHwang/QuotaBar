//! Isolated Windows Win32 API boundary for `quotabar-win`.
//!
//! This module tree is the sole place in `quotabar-win` where `unsafe` is permitted.
//! Every `unsafe` block carries a `// SAFETY:` comment and executes a single unsafe operation.

pub mod bubble;
pub mod credentials;
pub mod detail;
pub mod dib;
pub mod floating;
pub mod messages;
pub mod platform;
pub mod settings;
pub mod tray;
pub mod widgets;

use std::collections::BTreeMap;
use std::mem::{size_of, zeroed};
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::{Arc, mpsc};
use std::thread;

use quotabar_model::{Point, Rect};
use quotabar_runtime::{AppServerClient, AppServerConfig, RuntimeEvent};
use quotabar_updater::version::UtcTimestamp as UpdaterTimestamp;
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM, LRESULT, WAIT_OBJECT_0,
    WPARAM,
};
use windows_sys::Win32::System::RemoteDesktop::{
    NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification, WTSUnRegisterSessionNotification,
};
use windows_sys::Win32::System::Threading::{
    CreateEventW, CreateMutexW, EVENT_MODIFY_STATE, INFINITE, OpenEventW, SetEvent,
    WaitForMultipleObjects,
};
use windows_sys::Win32::UI::Controls::{
    ICC_BAR_CLASSES, ICC_LISTVIEW_CLASSES, ICC_PROGRESS_CLASS, ICC_STANDARD_CLASSES,
    INITCOMMONCONTROLSEX, InitCommonControlsEx,
};
use windows_sys::Win32::UI::Shell::{NIN_BALLOONHIDE, NIN_BALLOONTIMEOUT, NIN_BALLOONUSERCLICK};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWLP_USERDATA, GetMessageW,
    GetWindowLongPtrW, KillTimer, MB_ICONWARNING, MB_OK, MSG, MessageBoxW, PBT_APMRESUMEAUTOMATIC,
    PBT_APMSUSPEND, PostMessageW, PostQuitMessage, RegisterClassExW, RegisterWindowMessageW,
    SetTimer, SetWindowLongPtrW, TranslateMessage, WM_DISPLAYCHANGE, WM_LBUTTONUP,
    WM_POWERBROADCAST, WM_RBUTTONUP, WM_SETTINGCHANGE, WM_TIMECHANGE, WM_TIMER,
    WM_WTSSESSION_CHANGE, WNDCLASSEXW, WS_OVERLAPPED, WTS_SESSION_LOCK, WTS_SESSION_UNLOCK,
};

use crate::coordinator::AppCoordinator;
use crate::health::{
    CliMode, acknowledge_update_health, format_shutdown_diagnostic, now_utc, parse_cli_args,
    write_diagnostic_file,
};
use crate::notifications::ProductionBarkTransport;
use crate::paths::{
    EMBEDDED_NUMERIC_VERSION, SHOW_SETTINGS_EVENT_NAME, SHUTDOWN_EVENT_NAME, SINGLE_INSTANCE_MUTEX,
    WindowsAppPaths,
};
use crate::secrets::WindowsCredentialSecretStore;
use crate::view_model::{AppCommand, ShellEffect};
use crate::win32::bubble::BubbleWindow;
use crate::win32::detail::{DetailWindow, WM_OUTSIDE_MOUSE_DOWN};
use crate::win32::floating::{FloatingUiEvent, FloatingWindow};
use crate::win32::messages::MessageCenterWindow;
use crate::win32::platform::{
    current_hinstance, cursor_pos, enable_per_monitor_v2_dpi, is_on_current_desktop,
    is_system_dark_mode, local_timezone_offset, open_url, set_startup, startup_enabled,
    system_locale_name, to_wide, window_rect, windows_os_version, work_area_for_point,
};
use crate::win32::settings::SettingsWindow;
use crate::win32::tray::{TrayIcon, WM_TRAY_CALLBACK};

const CONTROLLER_CLASS: &str = "QuotaBarControllerWindow";
const TIMER_MAIN_ID: usize = 1;
const TIMER_POINTER_ID: usize = 2;

const WM_SIGNAL_QUIT: u32 = 0x8000 + 10;
const WM_SIGNAL_SHOW_SETTINGS: u32 = 0x8000 + 11;
const WM_RUNTIME_EVENT_READY: u32 = 0x8000 + 12;

/// Status summary used by Windows boundary unit tests.
#[must_use]
pub const fn shell_status() -> &'static str {
    "quotabar-win native Win32 shell"
}

/// Signals an existing named Windows event if present (used by `--quit` and second-instance wake).
#[must_use]
pub fn signal_named_event(name: &str) -> bool {
    let wide = to_wide(name);
    // SAFETY: Opening an existing named auto-reset event with modify rights.
    let handle = unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, wide.as_ptr()) };
    if handle.is_null() {
        return false;
    }
    // SAFETY: Signaling the opened event handle.
    let ok = unsafe { SetEvent(handle) } != 0;
    // SAFETY: Closing the event handle opened above.
    unsafe { CloseHandle(handle) };
    ok
}

struct OwnedHandle(HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: Closing kernel handle owned by this wrapper.
            unsafe { CloseHandle(self.0) };
            self.0 = null_mut();
        }
    }
}

struct ControllerApp {
    hwnd: HWND,
    taskbar_created_msg: u32,
    coordinator: AppCoordinator,
    tray: TrayIcon,
    floating: FloatingWindow,
    detail: DetailWindow,
    bubble: BubbleWindow,
    messages: MessageCenterWindow,
    settings: SettingsWindow,
    floating_rx: mpsc::Receiver<FloatingUiEvent>,
    ui_cmd_rx: mpsc::Receiver<AppCommand>,
    runtime: Option<AppServerClient>,
    runtime_rx: Option<mpsc::Receiver<RuntimeEvent>>,
    exiting: bool,
}

impl ControllerApp {
    fn drain_and_process(&mut self) {
        let now = now_utc();
        while let Ok(evt) = self.floating_rx.try_recv() {
            match evt {
                FloatingUiEvent::Command(cmd) => {
                    let effects = self.coordinator.handle_command(cmd, now);
                    self.apply_effects(effects);
                }
                FloatingUiEvent::RequestContextMenu => {
                    let effects = self
                        .coordinator
                        .handle_command(AppCommand::MenuOpenChanged(true), now);
                    self.apply_effects(effects);
                    let chosen = self.tray.show_context_menu(self.floating.hwnd());
                    let close_effects = self
                        .coordinator
                        .handle_command(AppCommand::MenuOpenChanged(false), now);
                    self.apply_effects(close_effects);
                    if let Some(cmd) = chosen {
                        let cmd_effects = self.coordinator.handle_command(cmd, now);
                        self.apply_effects(cmd_effects);
                    }
                }
                FloatingUiEvent::DpiChanged => {
                    self.floating.invalidate_cache();
                    let effects = self.coordinator.tick(now);
                    self.apply_effects(effects);
                }
            }
        }

        while let Ok(cmd) = self.ui_cmd_rx.try_recv() {
            let effects = self.coordinator.handle_command(cmd, now);
            self.apply_effects(effects);
        }

        let mut rt_events = Vec::new();
        if let Some(rx) = &self.runtime_rx {
            while let Ok(evt) = rx.try_recv() {
                rt_events.push(evt);
            }
        }
        for evt in rt_events {
            let effects = self.coordinator.handle_runtime_event(evt, now);
            self.apply_effects(effects);
        }
    }

    fn reload_runtime(&mut self) {
        if let Some(client) = self.runtime.take() {
            client.stop();
        }
        self.runtime_rx = None;

        let exe = self.coordinator.paths().bundled_codex_runtime();
        if !exe.is_file() {
            let effects = self.coordinator.handle_runtime_event(
                RuntimeEvent::Failure {
                    method: "initialize".to_owned(),
                    message: "Runtime unavailable".to_owned(),
                },
                now_utc(),
            );
            self.apply_effects(effects);
            return;
        }

        let codex_home = self.coordinator.paths().codex_home();
        let _ = std::fs::create_dir_all(&codex_home);
        let mut env_overrides = BTreeMap::new();
        env_overrides.insert(
            "CODEX_HOME".to_owned(),
            codex_home.to_string_lossy().into_owned(),
        );
        let mut config = AppServerConfig::new(exe);
        config.environment_overrides = env_overrides;
        config.timezone_offset = local_timezone_offset();

        let target_hwnd = self.hwnd as isize;
        let callback = Arc::new(move |_evt: RuntimeEvent| {
            let h = target_hwnd as HWND;
            if !h.is_null() {
                // SAFETY: Posting wake-up notification to our controller window from the runtime thread.
                let _ = unsafe { PostMessageW(h, WM_RUNTIME_EVENT_READY, 0, 0) };
            }
        });

        let (client, rx) = AppServerClient::new(config, Some(callback));
        let start_ok = client.start().is_ok();
        if start_ok {
            let _ = client.read_account();
        }
        self.runtime = Some(client);
        self.runtime_rx = Some(rx);
        if !start_ok {
            let effects = self.coordinator.handle_runtime_event(
                RuntimeEvent::Failure {
                    method: "initialize".to_owned(),
                    message: "Runtime unavailable".to_owned(),
                },
                now_utc(),
            );
            self.apply_effects(effects);
        }
    }

    #[allow(clippy::too_many_lines)]
    fn apply_effects(&mut self, effects: Vec<ShellEffect>) {
        let now = now_utc();
        for effect in effects {
            match effect {
                ShellEffect::RenderFloating(state) => {
                    self.floating.render(&state);
                }
                ShellEffect::RenderTray(state) => {
                    self.tray.update(&state);
                }
                ShellEffect::RenderDetail(state) => {
                    let anchor = if state.anchored_to_floating {
                        window_rect(self.floating.hwnd())
                    } else {
                        self.coordinator
                            .tray_anchor()
                            .map(|pt| Rect::new(pt.x, pt.y, 1.0, 1.0))
                    };
                    self.detail.render(&state, anchor);
                }
                ShellEffect::ShowBubble(bubble) => {
                    if self.floating.is_visible()
                        && is_on_current_desktop(self.floating.hwnd())
                        && let Some(anchor) = window_rect(self.floating.hwnd())
                    {
                        let _ = self.bubble.show(&bubble, anchor);
                    }
                }
                ShellEffect::HideBubble => {
                    self.bubble.hide();
                }
                ShellEffect::ShowSystemBalloon { id, title, body } => {
                    self.tray.show_balloon(id, &title, &body);
                }
                ShellEffect::OpenSettings(_page) => {
                    let vm = self.coordinator.settings_view_model(now);
                    self.settings
                        .render(&vm, self.coordinator.notifications.policy());
                    self.settings.show();
                }
                ShellEffect::RefreshSettings => {
                    if self.settings.is_visible() {
                        let vm = self.coordinator.settings_view_model(now);
                        self.settings
                            .render(&vm, self.coordinator.notifications.policy());
                    }
                }
                ShellEffect::OpenMessages => {
                    self.refresh_messages_window();
                    self.messages.show();
                }
                ShellEffect::RefreshMessages => {
                    if self.messages.is_visible() {
                        self.refresh_messages_window();
                    }
                }
                ShellEffect::RuntimeRefresh => {
                    if let Some(rt) = &self.runtime {
                        let _ = rt.refresh();
                    }
                }
                ShellEffect::RuntimeLogin => {
                    if let Some(rt) = &self.runtime {
                        let _ = rt.login();
                    }
                }
                ShellEffect::RuntimeCancelLogin => {
                    if let Some(rt) = &self.runtime {
                        let _ = rt.cancel_login();
                    }
                }
                ShellEffect::RuntimeLogout => {
                    if let Some(rt) = &self.runtime {
                        let _ = rt.logout();
                    }
                }
                ShellEffect::RuntimeReload => {
                    self.reload_runtime();
                }
                ShellEffect::SetStartupRegistry(enabled) => {
                    let exe = self.coordinator.paths().app_dir.join("QuotaBar.exe");
                    let changed = set_startup(enabled, &exe);
                    let effective = startup_enabled();
                    let effects = self.coordinator.handle_command(
                        AppCommand::StartupRegistryResult {
                            enabled: effective,
                            succeeded: changed && effective == enabled,
                        },
                        now,
                    );
                    self.apply_effects(effects);
                }
                ShellEffect::OpenUrl(url) => {
                    open_url(&url);
                }
                ShellEffect::WriteStandaloneDiagnostic(content) => {
                    write_diagnostic_file(&self.coordinator.paths().standalone_state(), &content);
                }
                ShellEffect::WriteShutdownDiagnostic(content) => {
                    write_diagnostic_file(&self.coordinator.paths().shutdown_state(), &content);
                }
                ShellEffect::ShowAlert(msg) => {
                    let title = to_wide("QuotaBar");
                    let body = to_wide(&msg);
                    // SAFETY: Displaying simple modal alert owned by controller window.
                    let _ = unsafe {
                        MessageBoxW(
                            self.hwnd,
                            body.as_ptr(),
                            title.as_ptr(),
                            MB_OK | MB_ICONWARNING,
                        )
                    };
                }
                ShellEffect::ExitApplication => {
                    self.perform_clean_shutdown();
                }
            }
        }
    }

    fn refresh_messages_window(&mut self) {
        let copy = self.coordinator.localization();
        let dark = self.coordinator.is_dark();
        let tz = local_timezone_offset();
        self.messages.refresh(
            self.coordinator.notifications.message_history(),
            self.coordinator.notifications.unread_count(),
            self.coordinator.notifications.current_epoch(),
            self.coordinator.notifications.message_storage_error(),
            self.coordinator.notifications.has_unpersisted_messages(),
            dark,
            tz,
            &copy,
        );
    }

    fn perform_clean_shutdown(&mut self) {
        if self.exiting {
            return;
        }
        self.exiting = true;
        let pid = std::process::id();
        let shutdown_path = self.coordinator.paths().shutdown_state();

        self.bubble.hide();
        self.detail.hide();
        self.messages.hide();
        self.settings.hide();
        self.tray.remove();

        write_diagnostic_file(
            &shutdown_path,
            &format_shutdown_diagnostic(pid, "runtime-disposing"),
        );
        if let Some(client) = self.runtime.take() {
            client.stop();
        }
        self.runtime_rx = None;
        write_diagnostic_file(
            &shutdown_path,
            &format_shutdown_diagnostic(pid, "runtime-disposed"),
        );

        // SAFETY: Exiting the Win32 message loop with exit code 0.
        unsafe { PostQuitMessage(0) };
    }
}

/// Entry point for the native Windows `QuotaBar.exe` binary.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn run_windows_app() -> i32 {
    enable_per_monitor_v2_dpi();

    let args: Vec<String> = std::env::args().skip(1).collect();
    let mode = parse_cli_args(&args);
    if mode == CliMode::Quit {
        let _ = signal_named_event(SHUTDOWN_EVENT_NAME);
        return 0;
    }

    let icc = INITCOMMONCONTROLSEX {
        dwSize: u32::try_from(size_of::<INITCOMMONCONTROLSEX>()).unwrap_or(8),
        dwICC: ICC_LISTVIEW_CLASSES | ICC_BAR_CLASSES | ICC_PROGRESS_CLASS | ICC_STANDARD_CLASSES,
    };
    // SAFETY: Initializing Windows Common Controls v6 prior to creating ListView/Trackbar/Progress controls.
    let _ = unsafe { InitCommonControlsEx(&raw const icc) };

    // Single-instance mutex (`Local\QuotaBar.Standalone`).
    let mutex_name = to_wide(SINGLE_INSTANCE_MUTEX);
    // SAFETY: Creating named single-instance mutex with valid NUL-terminated UTF-16 name.
    let mutex_handle = unsafe { CreateMutexW(null(), 1, mutex_name.as_ptr()) };
    if mutex_handle.is_null() {
        return 1;
    }
    // SAFETY: Checking whether another instance already holds `Local\QuotaBar.Standalone`.
    let already_exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    let _mutex_guard = OwnedHandle(mutex_handle);
    if already_exists {
        let _ = signal_named_event(SHOW_SETTINGS_EVENT_NAME);
        return 0;
    }

    let paths = WindowsAppPaths::resolve_default();
    if let CliMode::Run {
        update_health: Some(req),
    } = &mode
    {
        let current_exe = std::env::current_exe().unwrap_or_else(|_| Path::new("").to_path_buf());
        if acknowledge_update_health(
            req,
            &current_exe,
            &paths.update_locations(),
            UpdaterTimestamp::now(),
        )
        .is_err()
        {
            return 1;
        }
    }

    // Named auto-reset events for external `--quit` and second-instance wake.
    let shutdown_name = to_wide(SHUTDOWN_EVENT_NAME);
    // SAFETY: Creating auto-reset named shutdown event.
    let shutdown_event = unsafe { CreateEventW(null(), 0, 0, shutdown_name.as_ptr()) };
    let show_name = to_wide(SHOW_SETTINGS_EVENT_NAME);
    // SAFETY: Creating auto-reset named show-settings event.
    let show_event = unsafe { CreateEventW(null(), 0, 0, show_name.as_ptr()) };
    // SAFETY: Creating unnamed manual-reset stop event to terminate the event-watcher thread cleanly.
    let stop_watcher_event = unsafe { CreateEventW(null(), 1, 0, null()) };

    let _shutdown_guard = OwnedHandle(shutdown_event);
    let _show_guard = OwnedHandle(show_event);
    let _stop_guard = OwnedHandle(stop_watcher_event);

    let hinst = current_hinstance();
    let class_name = to_wide(CONTROLLER_CLASS);
    // SAFETY: `WNDCLASSEXW` is a plain POD struct valid when zeroed.
    let mut wc: WNDCLASSEXW = unsafe { zeroed() };
    wc.cbSize = u32::try_from(size_of::<WNDCLASSEXW>()).unwrap_or(0);
    wc.lpfnWndProc = Some(controller_wnd_proc);
    wc.hInstance = hinst;
    wc.lpszClassName = class_name.as_ptr();
    // SAFETY: Registering hidden controller window class.
    let _ = unsafe { RegisterClassExW(&raw const wc) };

    let title = to_wide("QuotaBarController");
    // SAFETY: Creating hidden top-level controller window for tray, timers, and broadcast messages.
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            hinst,
            null_mut(),
        )
    };
    if hwnd.is_null() {
        return 1;
    }

    let taskbar_msg_name = to_wide("TaskbarCreated");
    // SAFETY: Registering the shell `TaskbarCreated` broadcast message ID.
    let taskbar_created_msg = unsafe { RegisterWindowMessageW(taskbar_msg_name.as_ptr()) };

    // SAFETY: Registering for Windows session lock/unlock notifications on our controller window.
    let _ = unsafe { WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION) };

    let (floating_tx, floating_rx) = mpsc::channel();
    let (ui_cmd_tx, ui_cmd_rx) = mpsc::channel();

    let secrets: Arc<dyn crate::secrets::BarkSecretStore> = Arc::new(WindowsCredentialSecretStore);
    let bark_transport: Arc<dyn crate::notifications::BarkPushTransport> =
        Arc::new(ProductionBarkTransport::new());
    let now = now_utc();
    let coordinator = AppCoordinator::new(
        paths,
        EMBEDDED_NUMERIC_VERSION,
        windows_os_version(),
        system_locale_name(),
        local_timezone_offset(),
        is_system_dark_mode(),
        startup_enabled(),
        secrets,
        bark_transport,
        now,
    );

    let tray = TrayIcon::new(hwnd);
    let floating = FloatingWindow::new(floating_tx);
    let detail = DetailWindow::new(hwnd, ui_cmd_tx.clone());
    let bubble = BubbleWindow::new(ui_cmd_tx.clone());
    let messages = MessageCenterWindow::new(ui_cmd_tx.clone());
    let settings = SettingsWindow::new(
        ui_cmd_tx,
        Box::new(|| match crate::win32::credentials::read_bark_key() {
            crate::secrets::BarkSecretState::Available(k) => Some(k),
            _ => None,
        }),
    );

    let app = Box::new(ControllerApp {
        hwnd,
        taskbar_created_msg,
        coordinator,
        tray,
        floating,
        detail,
        bubble,
        messages,
        settings,
        floating_rx,
        ui_cmd_rx,
        runtime: None,
        runtime_rx: None,
        exiting: false,
    });
    let app_ptr = Box::into_raw(app);
    // SAFETY: Attaching `ControllerApp` pointer to `hwnd`.
    unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, app_ptr as isize) };

    // Spawn lightweight watcher thread for `Local\QuotaBar.Shutdown` & `Local\QuotaBar.ShowSettings`.
    let watcher_hwnd = hwnd as isize;
    let h_shutdown = shutdown_event as isize;
    let h_show = show_event as isize;
    let h_stop = stop_watcher_event as isize;
    let watcher = thread::Builder::new()
        .name("quotabar-ipc-events".to_owned())
        .spawn(move || {
            let handles = [h_shutdown as HANDLE, h_show as HANDLE, h_stop as HANDLE];
            loop {
                // SAFETY: Waiting on 3 valid event handles owned by `run_windows_app` (stopped before drop).
                let wait = unsafe { WaitForMultipleObjects(3, handles.as_ptr(), 0, INFINITE) };
                let target = watcher_hwnd as HWND;
                if wait == WAIT_OBJECT_0 {
                    // SAFETY: Posting graceful quit message to controller window.
                    let _ = unsafe { PostMessageW(target, WM_SIGNAL_QUIT, 0, 0) };
                    break;
                } else if wait == WAIT_OBJECT_0 + 1 {
                    // SAFETY: Posting show-settings wake message to controller window.
                    let _ = unsafe { PostMessageW(target, WM_SIGNAL_SHOW_SETTINGS, 0, 0) };
                } else {
                    break;
                }
            }
        });

    // Start timers: 1s main tick + 150ms pointer hover poll.
    // SAFETY: Installing periodic UI timers on our owned controller window.
    unsafe { SetTimer(hwnd, TIMER_MAIN_ID, 1_000, None) };
    // SAFETY: Installing pointer hover timer on our owned controller window.
    unsafe { SetTimer(hwnd, TIMER_POINTER_ID, 150, None) };

    // Initial render + launch bundled `codex.exe app-server --stdio`.
    {
        // SAFETY: `app_ptr` is uniquely owned on the UI thread.
        let app_ref = unsafe { &mut *app_ptr };
        let initial = app_ref.coordinator.start(now_utc());
        app_ref.apply_effects(initial);
        app_ref.reload_runtime();
    }

    // Standard Win32 message loop.
    // SAFETY: `MSG` is a plain POD struct valid when zeroed.
    let mut msg: MSG = unsafe { zeroed() };
    loop {
        // SAFETY: Blocking wait for next Win32 message on this thread.
        let rc = unsafe { GetMessageW(&raw mut msg, null_mut(), 0, 0) };
        if rc <= 0 {
            break;
        }
        // SAFETY: Translating virtual-key messages into character messages.
        unsafe { TranslateMessage(&raw const msg) };
        // SAFETY: Dispatching message to target window procedure.
        unsafe { DispatchMessageW(&raw const msg) };
        // Drain queued channel commands immediately after each dispatched message.
        // SAFETY: `app_ptr` remains alive until after the message loop exits.
        unsafe { (*app_ptr).drain_and_process() };
    }

    // Stop event watcher before closing event handles.
    if !stop_watcher_event.is_null() {
        // SAFETY: Signaling stop event so watcher thread exits cleanly.
        let _ = unsafe { SetEvent(stop_watcher_event) };
    }
    if let Ok(handle) = watcher {
        let _ = handle.join();
    }

    // SAFETY: Cleaning up timers, WTS session hook, and controller window.
    unsafe { KillTimer(hwnd, TIMER_MAIN_ID) };
    // SAFETY: Cleaning up pointer timer.
    unsafe { KillTimer(hwnd, TIMER_POINTER_ID) };
    // SAFETY: Unregistering WTS session notification.
    let _ = unsafe { WTSUnRegisterSessionNotification(hwnd) };
    // SAFETY: Clearing user data before destroying controller HWND.
    unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0) };
    // SAFETY: Destroying controller HWND.
    unsafe { DestroyWindow(hwnd) };

    // SAFETY: Reclaiming `Box<ControllerApp>` allocated above (drops runtime, windows, and tray cleanly).
    let mut boxed = unsafe { Box::from_raw(app_ptr) };
    if let Some(rt) = boxed.runtime.take() {
        rt.stop();
    }
    drop(boxed);
    0
}

#[allow(clippy::too_many_lines)]
unsafe extern "system" fn controller_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: Reading `GWLP_USERDATA` stored by `run_windows_app`.
    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *mut ControllerApp;
    if ptr.is_null() {
        // SAFETY: Forwarding messages prior to app attachment.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    // SAFETY: `ptr` is valid on the UI thread until after the message loop exits.
    let app = unsafe { &mut *ptr };
    let now = now_utc();

    if msg != 0 && msg == app.taskbar_created_msg {
        app.tray.add("QuotaBar");
        return 0;
    }

    match msg {
        WM_SIGNAL_QUIT => {
            let effects = app.coordinator.handle_command(AppCommand::Quit, now);
            app.apply_effects(effects);
            0
        }
        WM_SIGNAL_SHOW_SETTINGS => {
            let effects = app
                .coordinator
                .handle_command(AppCommand::OpenSettings(None), now);
            app.apply_effects(effects);
            0
        }
        WM_RUNTIME_EVENT_READY => {
            app.drain_and_process();
            0
        }
        WM_TIMER => {
            if wparam == TIMER_MAIN_ID {
                if let Some(runtime) = &app.runtime {
                    runtime.set_timezone_offset(local_timezone_offset());
                    runtime.expire_requests_before(now.as_millis().saturating_sub(20_000));
                }
                app.drain_and_process();
                let effects = app.coordinator.tick(now);
                app.apply_effects(effects);
            } else if wparam == TIMER_POINTER_ID && app.detail.is_visible() {
                let pt = cursor_pos();
                let over_floating =
                    window_rect(app.floating.hwnd()).is_some_and(|r| rect_contains(r, pt));
                let over_detail =
                    window_rect(app.detail.hwnd()).is_some_and(|r| rect_contains(r, pt));
                let effects = app.coordinator.handle_command(
                    AppCommand::PointerHoverPoll {
                        inside_floating_or_detail: over_floating || over_detail,
                    },
                    now,
                );
                app.apply_effects(effects);
            }
            0
        }
        WM_OUTSIDE_MOUSE_DOWN => {
            #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
            let px = f64::from((wparam & 0xFFFF) as i16);
            #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
            let py = f64::from(((wparam >> 16) & 0xFFFF) as i16);
            let pt = Point::new(px, py);
            let inside = window_rect(app.detail.hwnd()).is_some_and(|r| rect_contains(r, pt))
                || window_rect(app.floating.hwnd()).is_some_and(|r| rect_contains(r, pt))
                || (app.bubble.is_visible()
                    && window_rect(app.bubble.hwnd()).is_some_and(|r| rect_contains(r, pt)));
            let effects = app.coordinator.handle_command(
                AppCommand::OutsideClick {
                    inside_app_surface: inside,
                },
                now,
            );
            app.apply_effects(effects);
            0
        }
        WM_TRAY_CALLBACK => {
            let event_code = u32::try_from(lparam & 0xFFFF).unwrap_or(0);
            match event_code {
                WM_LBUTTONUP => {
                    let pt = cursor_pos();
                    let area = work_area_for_point(pt);
                    let effects = app.coordinator.handle_command(
                        AppCommand::ToggleTrayDetail {
                            cursor: pt,
                            work_area_bottom: area.y + area.height,
                        },
                        now,
                    );
                    app.apply_effects(effects);
                }
                WM_RBUTTONUP => {
                    let open_effects = app
                        .coordinator
                        .handle_command(AppCommand::MenuOpenChanged(true), now);
                    app.apply_effects(open_effects);
                    let chosen = app.tray.show_context_menu(hwnd);
                    let close_effects = app
                        .coordinator
                        .handle_command(AppCommand::MenuOpenChanged(false), now);
                    app.apply_effects(close_effects);
                    if let Some(cmd) = chosen {
                        let cmd_effects = app.coordinator.handle_command(cmd, now);
                        app.apply_effects(cmd_effects);
                    }
                }
                NIN_BALLOONUSERCLICK => {
                    if let Some(id) = app.tray.active_balloon_id().map(str::to_owned) {
                        app.tray.clear_active_balloon();
                        let effects = app
                            .coordinator
                            .handle_command(AppCommand::SystemBalloonClicked(id), now);
                        app.apply_effects(effects);
                    }
                }
                NIN_BALLOONTIMEOUT | NIN_BALLOONHIDE => {
                    app.tray.clear_active_balloon();
                    let effects = app
                        .coordinator
                        .handle_command(AppCommand::SystemBalloonClosed, now);
                    app.apply_effects(effects);
                }
                _ => {}
            }
            0
        }
        WM_POWERBROADCAST => {
            if wparam == (PBT_APMSUSPEND as usize) {
                let effects = app
                    .coordinator
                    .handle_command(AppCommand::PowerStateChanged { suspended: true }, now);
                app.apply_effects(effects);
            } else if wparam == (PBT_APMRESUMEAUTOMATIC as usize) {
                let effects = app
                    .coordinator
                    .handle_command(AppCommand::PowerStateChanged { suspended: false }, now);
                app.apply_effects(effects);
            }
            1
        }
        WM_WTSSESSION_CHANGE => {
            if wparam == (WTS_SESSION_LOCK as usize) {
                let effects = app
                    .coordinator
                    .handle_command(AppCommand::SessionLockChanged { locked: true }, now);
                app.apply_effects(effects);
            } else if wparam == (WTS_SESSION_UNLOCK as usize) {
                let effects = app
                    .coordinator
                    .handle_command(AppCommand::SessionLockChanged { locked: false }, now);
                app.apply_effects(effects);
            }
            0
        }
        WM_TIMECHANGE => {
            if let Some(runtime) = &app.runtime {
                runtime.set_timezone_offset(local_timezone_offset());
            }
            0
        }
        WM_SETTINGCHANGE | WM_DISPLAYCHANGE => {
            app.floating.invalidate_cache();
            let effects = app.coordinator.handle_command(
                AppCommand::SystemEnvironmentChanged {
                    system_dark: is_system_dark_mode(),
                },
                now,
            );
            app.apply_effects(effects);
            0
        }
        _ => {
            // SAFETY: Default window procedure for unhandled messages.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}

fn rect_contains(rect: Rect, pt: Point) -> bool {
    pt.x >= rect.x && pt.x <= rect.x + rect.width && pt.y >= rect.y && pt.y <= rect.y + rect.height
}
