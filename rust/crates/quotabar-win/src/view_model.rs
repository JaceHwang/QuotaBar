//! Cross-platform view models, dirty-diffable render snapshots, and command/effect enums.
//!
//! Because every render state derives `PartialEq`, the Win32 shell can perform strict
//! state-diff redraws — zero wasted `UpdateLayeredWindow`, `BitBlt`, or `Shell_NotifyIconW`
//! calls when state has not changed.

use std::collections::BTreeSet;

use quotabar_model::{
    AllowanceSnapshot, CodexDisplayLanguage, Point, QuotaColorComponents, QuotaColorScale,
    QuotaDetailContent, QuotaDetailFormatter, QuotaLocalization, QuotaResetCountdownFormatter,
    RefreshPhase, TimeZoneOffset, TokenUsageSnapshot, UtcTimestamp, WorkArea,
};
use quotabar_policy::{
    ExperienceNotification, ExperienceNotificationKind, MessageCenterKey, NotificationCategory,
    NotificationChannel, QuotaMood,
};

use crate::notifications::BarkStatus;
use crate::updates::UpdateOperationPhase;

/// RGB color triplet (`0..=255` per channel) for Win32 GDI/DIB rendering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RgbColor {
    /// Red channel.
    pub r: u8,
    /// Green channel.
    pub g: u8,
    /// Blue channel.
    pub b: u8,
}

impl RgbColor {
    /// Creates an RGB color.
    #[must_use]
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Converts to Win32 `COLORREF` (`0x00BBGGRR`).
    #[must_use]
    pub const fn to_colorref(self) -> u32 {
        (self.r as u32) | ((self.g as u32) << 8) | ((self.b as u32) << 16)
    }

    /// Converts [`QuotaColorComponents`] (HSB `0..=1`) to `RgbColor`.
    #[must_use]
    pub fn from_hsb(hsb: QuotaColorComponents) -> Self {
        let sector = (hsb.hue.rem_euclid(1.0)) * 6.0;
        let sat = hsb.saturation.clamp(0.0, 1.0);
        let val = hsb.brightness.clamp(0.0, 1.0);
        let chroma = val * sat;
        let second = chroma * (1.0 - ((sector % 2.0) - 1.0).abs());
        let offset = val - chroma;
        let (rf, gf, bf) = if sector < 1.0 {
            (chroma, second, 0.0)
        } else if sector < 2.0 {
            (second, chroma, 0.0)
        } else if sector < 3.0 {
            (0.0, chroma, second)
        } else if sector < 4.0 {
            (0.0, second, chroma)
        } else if sector < 5.0 {
            (second, 0.0, chroma)
        } else {
            (chroma, 0.0, second)
        };
        Self {
            r: to_u8_channel(rf + offset),
            g: to_u8_channel(gf + offset),
            b: to_u8_channel(bf + offset),
        }
    }

    /// Computes the quota accent color for a remaining percentage (`0..=100`).
    #[must_use]
    pub fn for_remaining_percent(percent: i32) -> Self {
        Self::from_hsb(QuotaColorScale::components(percent))
    }
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn to_u8_channel(value: f64) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// The 5 navigation pages of the Windows Settings window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsPage {
    /// Page 1: Account, login/logout, quota overview, troubleshooting reload.
    Account,
    /// Page 2: Theme, language, floating bar toggle/transparency, tray quota, launch at login.
    Display,
    /// Page 3: Notification policy matrix, dynamic thresholds, bubble controls, mood & celebration.
    Reminders,
    /// Page 4: Bark mobile push configuration, Credential Manager secret, test send, connection guide.
    Mobile,
    /// Page 5: About app, version, auto-update, update actions, Beta consent, related links.
    About,
}

impl SettingsPage {
    /// Ordered list of all 5 settings pages.
    pub const ALL: [Self; 5] = [
        Self::Account,
        Self::Display,
        Self::Reminders,
        Self::Mobile,
        Self::About,
    ];

    /// Stable string key matching legacy settings page identifiers.
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::Account => "account",
            Self::Display => "display",
            Self::Reminders => "moods",
            Self::Mobile => "mobile",
            Self::About => "updates",
        }
    }

    /// Localized navigation label for `copy`.
    #[must_use]
    pub const fn label(self, copy: &QuotaLocalization) -> &'static str {
        match self {
            Self::Account => copy.text("Account", "账户", "帳戶"),
            Self::Display => copy.text("Display", "显示", "顯示"),
            Self::Reminders => copy.text("Reminders", "提醒", "提醒"),
            Self::Mobile => copy.text("Mobile push", "手机推送", "手機推播"),
            Self::About => copy.text("About app", "关于应用", "關於應用"),
        }
    }
}

/// Character artwork variant displayed in the notification bubble.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BubbleArtwork {
    /// Recovery / quota restored mascot.
    Recovery,
    /// Bank credits expiring mascot.
    Bank,
    /// Software update / neutral mascot.
    Neutral,
    /// Quota low / depleted attention mascot.
    Attention,
}

impl BubbleArtwork {
    /// Asset PNG filename stem under `assets/NotificationCharacters/`.
    #[must_use]
    pub const fn asset_name(self) -> &'static str {
        match self {
            Self::Recovery => "recovery",
            Self::Bank => "bank",
            Self::Neutral => "neutral",
            Self::Attention => "attention",
        }
    }

    /// Resolves artwork variant for an [`ExperienceNotification`].
    #[must_use]
    pub const fn for_message(message: &ExperienceNotification) -> Self {
        if matches!(
            message.category,
            Some(NotificationCategory::QuotaLow | NotificationCategory::QuotaExhausted)
        ) {
            return Self::Attention;
        }
        match message.kind {
            ExperienceNotificationKind::Bank => Self::Bank,
            ExperienceNotificationKind::Update => Self::Neutral,
            ExperienceNotificationKind::Recovery | ExperienceNotificationKind::Test => {
                Self::Recovery
            }
        }
    }
}

/// Single quota row displayed inside the floating bar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FloatingQuotaRow {
    /// Localized period label (e.g. `"5h"` / `"5 小时"` / `"7d"`).
    pub period_label: String,
    /// Remaining percentage text (e.g. `"82%"`).
    pub percent_text: String,
    /// Accent RGB color for the remaining percentage.
    pub accent: RgbColor,
    /// Reset countdown summary (e.g. `"· 2h 15m"`).
    pub reset_text: String,
}

/// Dirty-diffable render snapshot for the frameless transparent floating bar.
///
/// If a newly computed [`FloatingRenderState`] equals the previously rendered state,
/// the Win32 shell skips `UpdateLayeredWindow` completely (zero wasted repaints).
#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct FloatingRenderState {
    /// Whether the floating bar should be visible.
    pub visible: bool,
    /// Dark theme active.
    pub dark: bool,
    /// Background alpha (`0..=255`) computed from `floating_background_transparency`.
    pub background_alpha: u8,
    /// Dimmed opacity when quota is unavailable (`140` vs `255`).
    pub window_alpha: u8,
    /// Current resolved quota mood.
    pub mood: QuotaMood,
    /// Whether mood character artwork is shown instead of `QuotaBar` icon.
    pub show_mood_character: bool,
    /// Whether recovery celebration stars are currently active.
    pub celebrating: bool,
    /// Whether the orange unread indicator dot is visible.
    pub has_unread: bool,
    /// Whether the hover close (`×`) button is visible.
    pub show_close_button: bool,
    /// Fallback phase text when no quota snapshot has arrived yet.
    pub phase_text: Option<String>,
    /// Up to 2 quota rows (`5h` / `7d`).
    pub rows: Vec<FloatingQuotaRow>,
    /// Tooltip / accessibility summary.
    pub tooltip: String,
    /// Close button tooltip.
    pub close_tooltip: String,
    /// Target logical width in DIPs (`220..=440`).
    pub logical_width: u32,
    /// Target logical height in DIPs (`30`).
    pub logical_height: u32,
    /// Saved floating X coordinate in physical pixels (`None` => top-right default).
    pub saved_x: Option<i32>,
    /// Saved floating Y coordinate in physical pixels (`None` => top-right default).
    pub saved_y: Option<i32>,
}

/// Localized menu item labels for both the tray and floating context menus.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuLabels {
    /// `"Quota details"`
    pub quota_details: String,
    /// `"Refresh"`
    pub refresh: String,
    /// `"Messages (N)"`
    pub messages: String,
    /// `"Show floating button"`
    pub show_floating: String,
    /// Checked state of `"Show floating button"`.
    pub floating_checked: bool,
    /// `"Check for updates…"`
    pub check_updates: String,
    /// `"Official website"`
    pub official_website: String,
    /// `"Sign in"` or `"Reconnect"`
    pub auth_action: String,
    /// Whether user is currently signed in (affects auth action behavior).
    pub signed_in: bool,
    /// `"Settings…"`
    pub settings: String,
    /// `"Quit"`
    pub quit: String,
}

/// Dirty-diffable render snapshot for the Windows system tray icon (`Shell_NotifyIconW`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayRenderState {
    /// Tooltip string (clamped to <= 127 UTF-16 code units for `NOTIFYICONDATAW.szTip`).
    pub tooltip: String,
    /// Trilingual menu labels and checkmarks.
    pub menu: MenuLabels,
}

/// Dirty-diffable render snapshot for the attached Detail Card popup.
#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::struct_excessive_bools)]
pub struct DetailRenderState {
    /// Whether the detail card should be visible.
    pub visible: bool,
    /// Dark theme active.
    pub dark: bool,
    /// Whether the detail card is locked open.
    pub locked: bool,
    /// Version badge string (e.g. `"v1.7.0"`).
    pub version_badge: String,
    /// Formatted detail card content from `quotabar_model::QuotaDetailFormatter`.
    pub content: Option<QuotaDetailContent>,
    /// Primary remaining percentage accent color.
    pub primary_accent: RgbColor,
    /// Secondary remaining percentage accent color.
    pub secondary_accent: Option<RgbColor>,
    /// Account display name for footer.
    pub account_name: String,
    /// Account initial letter for avatar badge.
    pub account_initial: String,
    /// Localized header/footer labels.
    pub lock_tooltip: String,
    /// Settings button tooltip.
    pub settings_tooltip: String,
    /// Resize handle tooltip.
    pub resize_tooltip: String,
    /// Tibo X tooltip.
    pub tibo_tooltip: String,
    /// Configured logical height (`>= 220.0`).
    pub logical_height: f64,
    /// Whether anchored to floating bar (`true`) or tray click point (`false`).
    pub anchored_to_floating: bool,
}

/// Dirty-diffable render snapshot for the Character Notification Bubble.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BubbleRenderState {
    /// Notification ID.
    pub id: String,
    /// Delivery token for click/ack validation.
    pub delivery_token: Option<String>,
    /// Character artwork variant.
    pub artwork: BubbleArtwork,
    /// Whether amber accent (Bank / Attention) or lavender accent (Recovery / Update) is used.
    pub amber_accent: bool,
    /// Category pill text.
    pub category_tag: String,
    /// Title text.
    pub title: String,
    /// Normalized display body text.
    pub body: String,
    /// Primary action button text.
    pub primary_label: String,
    /// Acknowledge button text.
    pub acknowledge_label: String,
    /// Dark theme active.
    pub dark: bool,
}

impl BubbleRenderState {
    /// Builds a [`BubbleRenderState`] from an [`ExperienceNotification`].
    #[must_use]
    pub fn from_message(
        message: &ExperienceNotification,
        dark: bool,
        copy: &QuotaLocalization,
    ) -> Self {
        let artwork = BubbleArtwork::for_message(message);
        let category_tag = if artwork == BubbleArtwork::Attention {
            copy.text("Quota reminder", "额度提醒", "額度提醒")
        } else {
            match message.kind {
                ExperienceNotificationKind::Bank => {
                    copy.text("Bank reminder", "权益提醒", "權益提醒")
                }
                ExperienceNotificationKind::Update => {
                    copy.text("Software update", "软件更新", "軟體更新")
                }
                ExperienceNotificationKind::Recovery | ExperienceNotificationKind::Test => {
                    copy.text("Quota update", "额度更新", "額度更新")
                }
            }
        };
        let amber_accent =
            message.kind == ExperienceNotificationKind::Bank || artwork == BubbleArtwork::Attention;
        let display_body = if matches!(
            message.kind,
            ExperienceNotificationKind::Recovery | ExperienceNotificationKind::Test
        ) {
            message
                .body
                .replace("额度剩余", "剩余")
                .replace("額度剩餘", "剩餘")
                .replace('；', " · ")
        } else {
            message.body.clone()
        };
        let primary_label = match message.kind {
            ExperienceNotificationKind::Bank => copy.text("View Bank", "查看 Bank", "查看 Bank"),
            ExperienceNotificationKind::Update => copy.text("Update now", "立即更新", "立即更新"),
            ExperienceNotificationKind::Recovery | ExperienceNotificationKind::Test => {
                copy.text("View details", "查看详情", "查看詳情")
            }
        };
        Self {
            id: message.id.clone(),
            delivery_token: message.delivery_token.clone(),
            artwork,
            amber_accent,
            category_tag: category_tag.to_owned(),
            title: message.title.clone(),
            body: display_body,
            primary_label: primary_label.to_owned(),
            acknowledge_label: copy.text("Got it", "知道了", "知道了").to_owned(),
            dark,
        }
    }
}

/// Complete view model snapshot for the 5-page Settings window.
#[derive(Debug, Clone, PartialEq)]
#[allow(clippy::struct_excessive_bools)]
pub struct SettingsRenderState {
    /// Currently selected page.
    pub selected_page: SettingsPage,
    /// Dark theme active.
    pub dark: bool,
    /// Window title (`"QuotaBar — Settings"`).
    pub window_title: String,
    /// Version badge string (`"v1.7.0"`).
    pub version_badge: String,
    /// Numeric/full version without leading `v` (e.g. `"1.7.0"`).
    pub version_short: String,
    /// Full display version (with Beta / development candidate labels).
    pub display_version: String,
    /// Effective display language.
    pub language: CodexDisplayLanguage,
    /// Saved language preference (`"system"`, `"zh-CN"`, `"zh-TW"`, `"en"`).
    pub language_pref: String,
    /// Saved theme preference (`"system"`, `"light"`, `"dark"`).
    pub theme_pref: String,
    /// Account display name.
    pub account_name: String,
    /// Account phase/plan/last-updated status text.
    pub account_status: String,
    /// Whether currently signed in.
    pub signed_in: bool,
    /// Current refresh phase.
    pub phase: RefreshPhase,
    /// Primary 5h remaining percent, if available.
    pub primary_remaining: Option<i32>,
    /// Secondary 7d remaining percent, if available.
    pub secondary_remaining: Option<i32>,
    /// Whether the current quota snapshot is fresh (`Ready` and <= 120s old).
    pub quota_is_current: bool,
    /// Quota freshness status label shown above overview cards when stale or unavailable.
    pub quota_state_text: String,
    /// Formatted detail/overview content for the Account page (`AccountQuotaOverview`).
    pub account_overview: Option<QuotaDetailContent>,
    /// Floating bar enabled.
    pub floating_enabled: bool,
    /// Floating background transparency (`0..=100`).
    pub floating_transparency: u32,
    /// Show quota info in tray tooltip.
    pub show_quota_in_tray: bool,
    /// Launch at login registry state.
    pub launch_at_login: bool,
    /// Notification policy active.
    pub policy_active: bool,
    /// Notification policy load failed.
    pub policy_load_failed: bool,
    /// Enabled master channels.
    pub enabled_channels: BTreeSet<NotificationChannel>,
    /// Low quota warning thresholds (%).
    pub low_thresholds: Vec<i32>,
    /// Bank expiry lead hours (h).
    pub bank_hours: Vec<i32>,
    /// Whether desktop bubbles are currently paused.
    pub bubbles_paused: bool,
    /// Quota mood icons enabled.
    pub moods_enabled: bool,
    /// Recovery celebration enabled.
    pub celebration_enabled: bool,
    /// Bark push enabled.
    pub bark_enabled: bool,
    /// Bark Device Key available.
    pub bark_has_key: bool,
    /// Bark test push in flight.
    pub bark_testing: bool,
    /// Bark status enum.
    pub bark_status: BarkStatus,
    /// Bark status localized string.
    pub bark_status_text: String,
    /// Automatic updates enabled.
    pub automatic_updates: bool,
    /// Legacy update reminders enabled.
    pub update_reminders: bool,
    /// Update feed check in flight.
    pub update_checking: bool,
    /// Update operation phase.
    pub update_phase: UpdateOperationPhase,
    /// Update download progress (`0..=100`).
    pub update_percent: u32,
    /// Available newer release version, if any.
    pub available_version: Option<String>,
    /// Release notes / summary text.
    pub release_notes: String,
    /// Update status text.
    pub update_status_text: String,
    /// Beta channel persisted state.
    pub beta_enabled: bool,
    /// Beta channel toggle busy.
    pub beta_busy: bool,
    /// Beta channel state description text.
    pub beta_state_text: String,
}

/// Every user or system command handled by [`crate::coordinator::AppCoordinator`].
#[derive(Debug, Clone, PartialEq)]
pub enum AppCommand {
    /// Left-click on tray icon or "Quota details" menu item.
    ToggleTrayDetail {
        /// Cursor point at click time.
        cursor: Point,
        /// Bottom edge Y of the monitor work area.
        work_area_bottom: f64,
    },
    /// Toggle quota details from settings, using the supplied fallback when the tray anchor is unknown.
    ToggleSettingsDetail(Point),
    /// Request an immediate quota refresh.
    Refresh,
    /// Open or activate the Message Center window.
    OpenMessages,
    /// Open or activate the Settings window (optionally selecting a page).
    OpenSettings(Option<SettingsPage>),
    /// Select a page inside the Settings window.
    SelectSettingsPage(SettingsPage),
    /// Toggle floating bar visibility.
    SetFloatingEnabled(bool),
    /// Set floating bar background transparency (`0..=100`).
    SetFloatingTransparency(f64),
    /// Toggle showing quota info in tray tooltip.
    SetShowQuotaInTray(bool),
    /// Toggle Windows Registry login autostart.
    SetLaunchAtLogin(bool),
    /// Synchronizes the effective startup setting after a registry write.
    StartupRegistryResult {
        /// Effective Startup Apps setting.
        enabled: bool,
        /// Whether the requested setting took effect.
        succeeded: bool,
    },
    /// Set interface theme (`"system"`, `"light"`, `"dark"`).
    SetTheme(String),
    /// Set interface language (`"system"`, `"zh-CN"`, `"zh-TW"`, `"en"`).
    SetLanguage(String),
    /// Toggle quota mood mode.
    SetMoodsEnabled(bool),
    /// Toggle quota recovery celebration.
    SetCelebrationEnabled(bool),
    /// Preview recovery celebration + sample bubble.
    PreviewCelebration,
    /// Hover enter/leave on the floating bar.
    FloatingHover(bool),
    /// Primary click on the floating bar.
    FloatingPrimaryClick,
    /// Close button clicked on the floating bar.
    FloatingClose,
    /// Floating bar drag started.
    FloatingDragStart,
    /// Floating bar drag ended at physical pixel position.
    FloatingDragEnd(Point),
    /// Context menu opened or closed on floating bar / tray.
    MenuOpenChanged(bool),
    /// Toggle detail card lock button.
    ToggleDetailLock,
    /// Detail card resized vertically.
    DetailResizeHeight(f64),
    /// Mouse click detected outside detail/floating/bubble windows.
    OutsideClick {
        /// Whether click was inside detail, floating, or bubble bounds.
        inside_app_surface: bool,
    },
    /// Pointer hover poll while detail card is open from floating bar.
    PointerHoverPoll {
        /// Whether cursor is currently over floating bar or detail card.
        inside_floating_or_detail: bool,
    },
    /// Character bubble primary action clicked.
    BubbleInteractionChanged(bool),
    /// Activates the current bubble action.
    BubbleAction {
        /// Notification ID.
        id: String,
        /// Delivery token.
        token: Option<String>,
    },
    /// Character bubble "Got it" clicked.
    BubbleAcknowledge {
        /// Notification ID.
        id: String,
        /// Delivery token.
        token: Option<String>,
    },
    /// System tray balloon clicked.
    SystemBalloonClicked(String),
    /// System tray balloon closed or timed out.
    SystemBalloonClosed,
    /// Toggle master notification channel switch.
    SetNotificationChannel {
        /// Target channel.
        channel: NotificationChannel,
        /// Enabled state.
        enabled: bool,
    },
    /// Toggle single matrix cell (`category`, `channel`).
    ToggleNotificationRule {
        /// Notification category row.
        category: NotificationCategory,
        /// Delivery channel column.
        channel: NotificationChannel,
    },
    /// Toggle all rows for a notification channel column.
    ToggleNotificationColumn(NotificationChannel),
    /// Update low quota remaining percentage thresholds.
    SetLowThresholds(Vec<i32>),
    /// Update Bank expiry lead hours.
    SetBankHours(Vec<i32>),
    /// Toggle 1-hour desktop bubble pause.
    ToggleBubblePause,
    /// Preview sample character bubble.
    PreviewBubble,
    /// Send sample test notification across enabled channels.
    SendTestNotification,
    /// Retry loading `notification-policy.json`.
    RetryNotificationPolicy,
    /// Open Windows system notification settings (`ms-settings:notifications`).
    OpenSystemNotificationSettings,
    /// Save Bark Device Key to Windows Credential Manager.
    SaveBarkKey(String),
    /// Clear Bark Device Key from Windows Credential Manager.
    ClearBarkKey,
    /// Send sample Bark test push.
    SendBarkTestPush,
    /// Refresh Bark secret status from Credential Manager.
    RefreshBarkStatus,
    /// Toggle automatic update checks.
    SetAutomaticUpdates(bool),
    /// Toggle legacy update reminders.
    SetUpdateReminders(bool),
    /// Trigger manual update feed check.
    CheckForUpdates,
    /// Start in-app update download & install.
    InstallUpdate,
    /// Cancel in-progress update download.
    CancelUpdate,
    /// Postpone update reminders for 24h.
    SnoozeUpdate,
    /// Skip the currently available update version.
    SkipUpdate,
    /// Open release notes URL for available update.
    OpenReleaseNotes,
    /// Enable or disable Beta experience (caller supplies 2-step confirmation result when enabling).
    SetBetaEnabled {
        /// Target enabled state.
        enabled: bool,
        /// Whether user confirmed step 1.
        confirmed_step1: bool,
        /// Whether user confirmed step 2.
        confirmed_step2: bool,
    },
    /// Mark a single message center record as read.
    MarkMessageRead(MessageCenterKey),
    /// Mark all message center records as read.
    MarkAllMessagesRead,
    /// Delete a single message center record.
    DeleteMessage(MessageCenterKey),
    /// Clear all read messages from message center.
    ClearReadMessages,
    /// Retry message center storage reload.
    RetryMessageStorage,
    /// Open latest view for a message record (updates page or quota detail).
    OpenMessageLatest(MessageCenterKey),
    /// Start official browser sign-in via `codex app-server`.
    Login,
    /// Cancel active sign-in flow.
    CancelLogin,
    /// Sign out isolated account.
    Logout,
    /// Reload bundled `codex.exe` runtime process.
    ReloadRuntime,
    /// Open an external HTTP/HTTPS link (website, GitHub, issues, Tibo, Bark).
    OpenExternalUrl(String),
    /// System power suspend/resume notification.
    PowerStateChanged {
        /// True when entering sleep/suspend, false on resume.
        suspended: bool,
    },
    /// Windows session lock/unlock notification.
    SessionLockChanged {
        /// True when screen locked.
        locked: bool,
    },
    /// System theme or display settings changed.
    SystemEnvironmentChanged {
        /// Updated system dark mode flag.
        system_dark: bool,
    },
    /// Graceful application quit.
    Quit,
}

/// Platform side-effects returned by [`crate::coordinator::AppCoordinator`] for the Win32 shell.
#[derive(Debug, Clone, PartialEq)]
pub enum ShellEffect {
    /// Update the frameless floating bar (only emitted when dirty!).
    RenderFloating(FloatingRenderState),
    /// Update the system tray tooltip & menu (only emitted when dirty!).
    RenderTray(TrayRenderState),
    /// Update or hide the attached detail card popup.
    RenderDetail(Box<DetailRenderState>),
    /// Show the character notification bubble.
    ShowBubble(BubbleRenderState),
    /// Hide the character notification bubble.
    HideBubble,
    /// Show a Windows tray balloon notification.
    ShowSystemBalloon {
        /// Notification ID.
        id: String,
        /// Balloon title.
        title: String,
        /// Balloon body.
        body: String,
    },
    /// Open or bring Settings window to foreground (and sync its view model).
    OpenSettings(SettingsPage),
    /// Refresh Settings window if currently open.
    RefreshSettings,
    /// Open or bring Message Center window to foreground.
    OpenMessages,
    /// Refresh Message Center window if currently open.
    RefreshMessages,
    /// Start/trigger runtime refresh on `AppServerClient`.
    RuntimeRefresh,
    /// Start official browser login on `AppServerClient`.
    RuntimeLogin,
    /// Cancel login on `AppServerClient`.
    RuntimeCancelLogin,
    /// Logout on `AppServerClient`.
    RuntimeLogout,
    /// Restart `AppServerClient` subprocess.
    RuntimeReload,
    /// Update Windows Registry autostart key.
    SetStartupRegistry(bool),
    /// Open a validated URL via `ShellExecuteW`.
    OpenUrl(String),
    /// Persist `standalone-state.txt` diagnostic line.
    WriteStandaloneDiagnostic(String),
    /// Persist `shutdown-state.txt` diagnostic line.
    WriteShutdownDiagnostic(String),
    /// Show a lightweight error message box.
    ShowAlert(String),
    /// Exit the Win32 message loop cleanly.
    ExitApplication,
}

/// Builds the localized phase label matching C# `Copy.PhaseLabel`.
#[must_use]
pub const fn phase_label(phase: RefreshPhase, copy: &QuotaLocalization) -> &'static str {
    match phase {
        RefreshPhase::Loading => copy.text("Loading…", "加载中…", "載入中…"),
        RefreshPhase::Ready => copy.text("Up to date", "已更新", "已更新"),
        RefreshPhase::Offline => copy.text("Offline", "离线", "離線"),
        RefreshPhase::NeedsLogin => copy.text("Sign in required", "需要登录", "需要登入"),
        RefreshPhase::SigningIn => copy.text("Signing in…", "登录中…", "登入中…"),
        RefreshPhase::Unsupported => {
            copy.text("Runtime unavailable", "运行时不可用", "執行環境不可用")
        }
    }
}

/// Builds a concise indicator summary matching C# `Copy.Indicator` for tray tooltips.
#[must_use]
pub fn indicator_summary(
    quota: Option<&AllowanceSnapshot>,
    phase: RefreshPhase,
    copy: &QuotaLocalization,
) -> String {
    let Some(q) = quota else {
        return format!("QuotaBar · {}", phase_label(phase, copy));
    };
    let mut parts = Vec::new();
    let p_label = period_short_label(q.primary.window_duration_mins, copy);
    parts.push(format!("{p_label} {}%", q.primary.remaining_percent));
    if let Some(sec) = &q.secondary {
        let s_label = period_short_label(sec.window_duration_mins, copy);
        parts.push(format!("{s_label} {}%", sec.remaining_percent));
    }
    format!("QuotaBar · {}", parts.join(" · "))
}

/// Builds a concise localized period label (`5h`, `7d`, etc.) for floating rows and tooltips.
#[must_use]
pub fn period_short_label(minutes: Option<i64>, copy: &QuotaLocalization) -> String {
    match minutes {
        Some(m) if m >= 1440 && m % 1440 == 0 => {
            let days = m / 1440;
            copy.text(
                &format!("{days}d"),
                &format!("{days} 天"),
                &format!("{days} 天"),
            )
            .to_owned()
        }
        Some(m) if m >= 60 && m % 60 == 0 => {
            let hours = m / 60;
            copy.text(
                &format!("{hours}h"),
                &format!("{hours} 小时"),
                &format!("{hours} 小時"),
            )
            .to_owned()
        }
        Some(m) if m > 0 => copy
            .text(&format!("{m}m"), &format!("{m} 分钟"), &format!("{m} 分鐘"))
            .to_owned(),
        _ => copy.text("Quota", "额度", "額度").to_owned(),
    }
}

/// Builds floating quota rows for `quota`.
#[must_use]
pub fn build_floating_rows(
    quota: &AllowanceSnapshot,
    now: UtcTimestamp,
    language: CodexDisplayLanguage,
    copy: &QuotaLocalization,
) -> Vec<FloatingQuotaRow> {
    let mut rows = Vec::with_capacity(2);
    for window in std::iter::once(&quota.primary).chain(quota.secondary.iter()) {
        let rem = window.remaining_percent;
        let reset = QuotaResetCountdownFormatter::format(window.resets_at, now, language);
        rows.push(FloatingQuotaRow {
            period_label: period_short_label(window.window_duration_mins, copy),
            percent_text: format!("{rem}%"),
            accent: RgbColor::for_remaining_percent(rem),
            reset_text: format!("· {reset}"),
        });
    }
    rows
}

/// Formats detail card content using `quotabar_model::QuotaDetailFormatter`.
#[must_use]
pub fn build_detail_content(
    quota: &AllowanceSnapshot,
    tokens: Option<&TokenUsageSnapshot>,
    footer_name: Option<String>,
    footer_avatar_url: Option<String>,
    now: UtcTimestamp,
    language: CodexDisplayLanguage,
    tz: TimeZoneOffset,
) -> QuotaDetailContent {
    QuotaDetailFormatter::content(
        quota,
        tokens,
        footer_name,
        footer_avatar_url,
        now,
        language,
        tz,
    )
}

/// Formats localized Bark status string for Settings Page 4.
#[must_use]
pub const fn bark_status_label(status: BarkStatus, copy: &QuotaLocalization) -> &'static str {
    match status {
        BarkStatus::NotConfigured => copy.text("Not configured", "未配置", "尚未設定"),
        BarkStatus::Configured => copy.text("Configured", "已配置", "已設定"),
        BarkStatus::StorageUnavailable => copy.text(
            "Secure storage unavailable",
            "安全存储不可用",
            "安全儲存空間無法使用",
        ),
        BarkStatus::Sending => copy.text("Sending…", "请求中…", "請求中…"),
        BarkStatus::Accepted => copy.text(
            "Bark service accepted the push",
            "Bark 服务已接受",
            "Bark 服務已接受",
        ),
        BarkStatus::Rejected => copy.text("Send failed", "发送失败", "傳送失敗"),
        BarkStatus::InvalidKey => copy.text(
            "Enter a valid Device Key, not a URL",
            "请输入有效 Device Key，请勿填网址",
            "請輸入有效 Device Key，請勿填網址",
        ),
        BarkStatus::HistoryRecovery => copy.text(
            "Reminder history recovered; enable again to resume new reminders",
            "提醒记录已恢复；请重新开启以接收新提醒",
            "提醒記錄已恢復；請重新開啟以接收新提醒",
        ),
        BarkStatus::PersistenceUnavailable => copy.text(
            "Could not save push state; automatic delivery paused",
            "无法保存推送状态；自动推送已暂停",
            "無法儲存推播狀態；自動推播已暫停",
        ),
        BarkStatus::Unknown => copy.text(
            "Send failed or result unknown",
            "发送失败或结果未知",
            "傳送失敗或結果不明",
        ),
    }
}

/// Truncates a string to at most `max_chars` Unicode scalar values, appending `…` if truncated.
#[must_use]
pub fn truncate_tooltip(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// Formats local `HH:MM:SS` wall-clock time from `timestamp` + `tz`.
#[must_use]
pub fn format_hms(timestamp: UtcTimestamp, tz: TimeZoneOffset) -> String {
    let dt = timestamp.to_civil(tz);
    format!("{:02}:{:02}:{:02}", dt.hour, dt.minute, dt.second)
}

/// Safely clamps `desired` into `[min_width, max_width]` without panicking when
/// narrow windows or high-DPI scaling cause `min_width > max_width`.
#[must_use]
pub fn clamped_span(desired: i32, min_width: i32, max_width: i32) -> i32 {
    let upper = max_width.max(1);
    let lower = min_width.clamp(1, upper);
    desired.clamp(lower, upper)
}

/// Computes DPI-scaled, work-area-fitted physical pixel bounds `(x, y, w, h)` for a
/// resizable top-level window given its target logical size in DIPs.
#[must_use]
#[allow(clippy::cast_possible_truncation)]
pub fn scaled_top_level_bounds(
    work: WorkArea,
    logical_w: f64,
    logical_h: f64,
    scale: f64,
) -> (i32, i32, i32, i32) {
    let safe_scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let margin = (24.0 * safe_scale).round().max(0.0);
    let work_w = if work.width.is_finite() {
        work.width.max(1.0)
    } else {
        1920.0
    };
    let work_h = if work.height.is_finite() {
        work.height.max(1.0)
    } else {
        1040.0
    };
    let max_w = (work_w - margin * 2.0).max(work_w.min(320.0));
    let max_h = (work_h - margin * 2.0).max(work_h.min(240.0));
    let w = (logical_w * safe_scale).round().clamp(1.0, max_w);
    let h = (logical_h * safe_scale).round().clamp(1.0, max_h);
    let x = work.x + ((work_w - w) * 0.5).max(0.0);
    let y = work.y + ((work_h - h) * 0.5).max(0.0);
    (
        x.round() as i32,
        y.round() as i32,
        w.round() as i32,
        h.round() as i32,
    )
}
