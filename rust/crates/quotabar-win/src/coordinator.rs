//! Platform-independent application coordinator managing all `QuotaBar` Windows state,
//! dirty-state diffing, runtime event handling, notifications, and update orchestration.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::Arc;

use quotabar_model::{
    AccountIdentity, AllowanceSnapshot, CodexDisplayLanguage, CodexLanguageResolver, Point,
    QuotaDetailInteractionState, QuotaLocalization, RefreshPhase, TimeZoneOffset,
    TokenUsageSnapshot, TrayClickGate, UtcTimestamp,
};
use quotabar_policy::{
    ExperienceCopy, LegacyNotificationPreferences, NotificationCategory, NotificationChannel,
    ObservationSource, QuotaMood, QuotaObservation, RefreshState,
};
use quotabar_runtime::RuntimeEvent;
use quotabar_store::{AppPreferences, PreferencesStore};

use crate::health::{format_shutdown_diagnostic, format_standalone_diagnostic};
use crate::notifications::{BarkPushTransport, NotificationEffect, NotificationHub};
use crate::paths::WindowsAppPaths;
use crate::secrets::BarkSecretStore;
use crate::updates::UpdateController;
use crate::view_model::{
    AppCommand, BubbleRenderState, DetailRenderState, FloatingRenderState, MenuLabels, RgbColor,
    SettingsPage, SettingsRenderState, ShellEffect, TrayRenderState, bark_status_label,
    build_detail_content, build_floating_rows, format_hms, indicator_summary, phase_label,
    truncate_tooltip,
};

/// Platform-independent coordinator driving the native Win32 shell.
#[allow(clippy::struct_excessive_bools)]
pub struct AppCoordinator {
    paths: WindowsAppPaths,
    pid: u32,
    system_locale: String,
    tz: TimeZoneOffset,
    system_dark: bool,
    launch_at_login: bool,

    pref_store: PreferencesStore,
    preferences: AppPreferences,
    refresh_state: RefreshState,
    snapshot: Option<AllowanceSnapshot>,
    tokens: Option<TokenUsageSnapshot>,
    identity: Option<AccountIdentity>,

    interaction: QuotaDetailInteractionState,
    tray_click_gate: TrayClickGate,
    tray_detail: bool,
    tray_locked: bool,
    detail_from_floating: bool,
    tray_anchor: Option<Point>,
    floating_hovered: bool,
    floating_dragging: bool,
    celebrating: bool,
    celebrating_until_ms: Option<i64>,
    menu_open: bool,
    sleeping: bool,
    screen_locked: bool,
    stopping: bool,

    selected_settings_page: SettingsPage,

    /// Notification policy, message center, experience/warning engines, and Bark controller.
    pub notifications: NotificationHub,
    /// Software update feed checker, Beta consent, and in-app helper handoff controller.
    pub updates: UpdateController,

    last_floating: Option<FloatingRenderState>,
    last_tray: Option<TrayRenderState>,
    last_detail: Option<DetailRenderState>,
    last_diagnostic: Option<String>,
}

impl AppCoordinator {
    /// Initializes a new coordinator with persisted stores under `paths`.
    #[allow(clippy::too_many_arguments)]
    #[must_use]
    pub fn new(
        paths: WindowsAppPaths,
        embedded_numeric: &str,
        os_version: String,
        system_locale: String,
        tz: TimeZoneOffset,
        system_dark: bool,
        launch_at_login: bool,
        secrets: Arc<dyn BarkSecretStore>,
        bark_transport: Arc<dyn BarkPushTransport>,
        now: UtcTimestamp,
    ) -> Self {
        let _ = std::fs::create_dir_all(&paths.data_root);
        let has_legacy = paths.has_legacy_settings();
        let mut pref_store = PreferencesStore::new(paths.preferences());
        let mut preferences = pref_store.load();

        let legacy = has_legacy.then_some(LegacyNotificationPreferences {
            mode: preferences.notifications.mode,
            recovery: preferences.experience.recovery,
            celebration: preferences.experience.celebration,
            bank: preferences.experience.bank,
            updates_reminders: preferences.update_reminders,
            bark_enabled: preferences.bark.enabled,
            paused_until: preferences.notifications.paused_until,
        });

        let (notifications, bark_pref_changed) = NotificationHub::new(
            &paths,
            preferences.notifications,
            preferences.experience,
            preferences.bark.clone(),
            legacy,
            secrets,
            bark_transport,
        );
        if bark_pref_changed {
            preferences.bark = notifications.bark.preferences().clone();
            let _ = pref_store.save(&preferences);
        }

        let updates = UpdateController::new(paths.clone(), embedded_numeric, os_version, now);

        Self {
            paths,
            pid: std::process::id(),
            system_locale,
            tz,
            system_dark,
            launch_at_login,
            pref_store,
            preferences,
            refresh_state: RefreshState::new(),
            snapshot: None,
            tokens: None,
            identity: None,
            interaction: QuotaDetailInteractionState::new(),
            tray_click_gate: TrayClickGate::new(),
            tray_detail: false,
            tray_locked: false,
            detail_from_floating: false,
            tray_anchor: None,
            floating_hovered: false,
            floating_dragging: false,
            celebrating: false,
            celebrating_until_ms: None,
            menu_open: false,
            sleeping: false,
            screen_locked: false,
            stopping: false,
            selected_settings_page: SettingsPage::Reminders,
            notifications,
            updates,
            last_floating: None,
            last_tray: None,
            last_detail: None,
            last_diagnostic: None,
        }
    }

    /// Current validated preferences.
    #[must_use]
    pub const fn preferences(&self) -> &AppPreferences {
        &self.preferences
    }

    /// Current refresh phase.
    #[must_use]
    pub const fn phase(&self) -> RefreshPhase {
        self.refresh_state.phase()
    }

    /// Current quota snapshot, if loaded.
    #[must_use]
    pub const fn snapshot(&self) -> Option<&AllowanceSnapshot> {
        self.snapshot.as_ref()
    }

    /// Current token usage snapshot, if loaded.
    #[must_use]
    pub const fn tokens(&self) -> Option<&TokenUsageSnapshot> {
        self.tokens.as_ref()
    }

    /// Current account identity, if signed in.
    #[must_use]
    pub const fn identity(&self) -> Option<&AccountIdentity> {
        self.identity.as_ref()
    }

    /// Application paths.
    #[must_use]
    pub const fn paths(&self) -> &WindowsAppPaths {
        &self.paths
    }

    /// Currently selected settings page.
    #[must_use]
    pub const fn selected_settings_page(&self) -> SettingsPage {
        self.selected_settings_page
    }

    /// Last tray anchor point for detail card placement when opened from tray.
    #[must_use]
    pub const fn tray_anchor(&self) -> Option<Point> {
        self.tray_anchor
    }

    /// Effective display language resolved from preferences and OS locale.
    #[must_use]
    pub fn display_language(&self) -> CodexDisplayLanguage {
        match self.preferences.language.as_str() {
            "zh-CN" => CodexDisplayLanguage::SimplifiedChinese,
            "zh-TW" => CodexDisplayLanguage::TraditionalChinese,
            "en" => CodexDisplayLanguage::English,
            _ => CodexLanguageResolver::map(&self.system_locale),
        }
    }

    /// Localized copy helper for the active display language.
    #[must_use]
    pub fn localization(&self) -> QuotaLocalization {
        QuotaLocalization::new(self.display_language())
    }

    /// Effective dark mode flag.
    #[must_use]
    pub fn is_dark(&self) -> bool {
        match self.preferences.theme.as_str() {
            "dark" => true,
            "light" => false,
            _ => self.system_dark,
        }
    }

    /// Records the initial render & diagnostic state on startup.
    pub fn start(&mut self, now: UtcTimestamp) -> Vec<ShellEffect> {
        let mut effects = Vec::new();
        self.emit_renders(now, &mut effects);
        effects
    }

    /// Processes a periodic 1s/5s timer tick (refresh cadence, update checks, notifications).
    pub fn tick(&mut self, now: UtcTimestamp) -> Vec<ShellEffect> {
        if self.stopping {
            return Vec::new();
        }
        let mut effects = Vec::new();

        if self
            .celebrating_until_ms
            .is_some_and(|until| now.as_millis() >= until)
        {
            self.celebrating = false;
            self.celebrating_until_ms = None;
        }

        if !self.sleeping && self.refresh_state.should_refresh(now) {
            effects.push(ShellEffect::RuntimeRefresh);
        }

        self.updates
            .check(false, self.preferences.automatic_updates, now);

        let reminders_enabled = self
            .notifications
            .update_reminders_enabled(self.preferences.update_reminders);
        let poll_res = self.updates.poll(reminders_enabled, now);
        let should_quit = poll_res.should_quit_for_handoff;
        if poll_res.state_changed {
            effects.push(ShellEffect::RefreshSettings);
        }
        if let Some(reminder) = poll_res.reminder {
            let version = reminder.version;
            let summary = reminder.summary;
            let generation = reminder.generation;
            let copy = self.localization();
            let is_beta =
                quotabar_model::ProductVersion::parse(&version).is_ok_and(|v| v.is_beta());
            let ch = if is_beta {
                copy.text("Beta", "内测版", "內測版")
            } else {
                copy.text("Stable", "正式版", "正式版")
            };
            let title = format!(
                "QuotaBar {} {ch} {version}",
                copy.text("update available", "有新版本", "有新版本")
            );
            let body = summary.unwrap_or_else(|| {
                copy.text(
                    "Click to view release notes",
                    "点击查看更新说明",
                    "點擊查看更新說明",
                )
                .to_owned()
            });
            let notif_effects = self
                .notifications
                .enqueue_update_reminder(&version, title, body, generation, now);
            self.translate_notification_effects(notif_effects, now, &mut effects);
        }

        let tick_effects = self.notifications.tick(now);
        self.translate_notification_effects(tick_effects, now, &mut effects);

        if should_quit {
            effects.extend(self.handle_command(AppCommand::Quit, now));
            return effects;
        }

        self.emit_renders(now, &mut effects);
        effects
    }

    /// Processes an incoming [`RuntimeEvent`] from `quotabar-runtime::AppServerClient`.
    pub fn handle_runtime_event(
        &mut self,
        event: RuntimeEvent,
        now: UtcTimestamp,
    ) -> Vec<ShellEffect> {
        if self.stopping {
            return Vec::new();
        }
        let mut effects = Vec::new();
        let mut open_settings_for_login = false;

        match event {
            RuntimeEvent::QuotaRead {
                snapshot,
                bank_field_state,
            } => {
                let obs = QuotaObservation {
                    epoch: self.notifications.current_epoch().to_owned(),
                    sequence: 0,
                    received_at: now,
                    quota: snapshot,
                    bank_field_state,
                    source: ObservationSource::FullRead,
                };
                let lang = self.display_language();
                let notif_effects = self.notifications.observe_quota(
                    obs,
                    self.preferences.experience,
                    lang,
                    self.tz,
                    now,
                );
                self.translate_notification_effects(notif_effects, now, &mut effects);
            }
            RuntimeEvent::Quota { snapshot } => {
                self.snapshot = Some(snapshot);
                self.refresh_state.received_quota(now);
                effects.push(ShellEffect::RefreshSettings);
            }
            RuntimeEvent::TokenUsage { snapshot } => {
                self.tokens = Some(snapshot);
                effects.push(ShellEffect::RefreshSettings);
            }
            RuntimeEvent::Identity { identity } => {
                self.identity = Some(identity);
                effects.push(ShellEffect::RefreshSettings);
            }
            RuntimeEvent::AccountCleared => {
                let notif_effects = self.notifications.clear_account();
                self.snapshot = None;
                self.tokens = None;
                self.identity = None;
                self.translate_notification_effects(notif_effects, now, &mut effects);
                effects.push(ShellEffect::RefreshSettings);
            }
            RuntimeEvent::LoggedOut => {
                self.refresh_state.login_completed(false);
                effects.push(ShellEffect::RefreshSettings);
            }
            RuntimeEvent::LoginCompleted { success } => {
                self.refresh_state.login_completed(success);
                if success {
                    effects.push(ShellEffect::RuntimeRefresh);
                }
                effects.push(ShellEffect::RefreshSettings);
            }
            RuntimeEvent::LoginUrl { url } => {
                effects.push(ShellEffect::OpenUrl(url));
            }
            RuntimeEvent::Failure { method, message } => {
                self.refresh_state.receive_error(&method, &message, now);
                if self.refresh_state.phase() != RefreshPhase::Ready {
                    let notif_effects = self.notifications.reset_baseline(true);
                    self.translate_notification_effects(notif_effects, now, &mut effects);
                }
                if method == "account/login/start" {
                    self.refresh_state.login_completed(false);
                }
                if self.refresh_state.phase() == RefreshPhase::NeedsLogin {
                    open_settings_for_login = true;
                }
                effects.push(ShellEffect::RefreshSettings);
            }
        }

        self.emit_renders(now, &mut effects);
        if open_settings_for_login {
            self.selected_settings_page = SettingsPage::Account;
            effects.push(ShellEffect::OpenSettings(SettingsPage::Account));
        }
        effects
    }

    /// Processes a user or system [`AppCommand`] and returns all required [`ShellEffect`]s.
    #[allow(clippy::too_many_lines)]
    pub fn handle_command(&mut self, command: AppCommand, now: UtcTimestamp) -> Vec<ShellEffect> {
        if self.stopping && !matches!(command, AppCommand::Quit) {
            return Vec::new();
        }
        let mut effects = Vec::new();

        match command {
            AppCommand::ToggleSettingsDetail(fallback_anchor) => {
                let anchor = self.tray_anchor.unwrap_or(fallback_anchor);
                return self.handle_command(
                    AppCommand::ToggleTrayDetail {
                        cursor: anchor,
                        work_area_bottom: anchor.y,
                    },
                    now,
                );
            }
            AppCommand::ToggleTrayDetail {
                cursor,
                work_area_bottom,
            } => {
                if self.tray_click_gate.suppress_tray_click() {
                    return effects;
                }
                if self.snapshot.is_none() {
                    self.selected_settings_page = SettingsPage::Account;
                    effects.push(ShellEffect::OpenSettings(SettingsPage::Account));
                } else {
                    self.interaction.reset();
                    self.detail_from_floating = false;
                    self.tray_locked = false;
                    self.tray_anchor = Some(Point::new(cursor.x, work_area_bottom));
                    self.tray_detail = !self.tray_detail;
                    if self.tray_detail {
                        effects.push(ShellEffect::RuntimeRefresh);
                    }
                }
            }
            AppCommand::Refresh => {
                if !self.sleeping
                    && !matches!(
                        self.refresh_state.phase(),
                        RefreshPhase::NeedsLogin | RefreshPhase::SigningIn
                    )
                {
                    effects.push(ShellEffect::RuntimeRefresh);
                }
            }
            AppCommand::OpenMessages => {
                effects.push(ShellEffect::OpenMessages);
            }
            AppCommand::OpenSettings(page) => {
                if let Some(p) = page {
                    self.selected_settings_page = p;
                }
                if self.selected_settings_page == SettingsPage::Mobile {
                    self.notifications.bark.refresh_secret_status();
                }
                effects.push(ShellEffect::OpenSettings(self.selected_settings_page));
            }
            AppCommand::SelectSettingsPage(page) => {
                self.selected_settings_page = page;
                if page == SettingsPage::Mobile {
                    self.notifications.bark.refresh_secret_status();
                }
                effects.push(ShellEffect::RefreshSettings);
            }
            AppCommand::SetFloatingEnabled(enabled) => {
                let mut next = self.preferences.clone();
                next.floating_enabled = enabled;
                self.save_preferences(next, now, &mut effects);
                if !self.preferences.floating_enabled {
                    self.interaction.reset();
                    self.celebrating = false;
                    if self.detail_from_floating {
                        self.tray_detail = false;
                        self.tray_locked = false;
                    }
                }
                effects.push(ShellEffect::RefreshSettings);
            }
            AppCommand::SetFloatingTransparency(value) => {
                let mut next = self.preferences.clone();
                next.floating_background_transparency = value.round().clamp(0.0, 100.0);
                self.save_preferences(next, now, &mut effects);
            }
            AppCommand::SetShowQuotaInTray(enabled) => {
                let mut next = self.preferences.clone();
                next.shows_quota_information = enabled;
                self.save_preferences(next, now, &mut effects);
            }
            AppCommand::SetLaunchAtLogin(enabled) => {
                effects.push(ShellEffect::SetStartupRegistry(enabled));
            }
            AppCommand::StartupRegistryResult { enabled, succeeded } => {
                self.launch_at_login = enabled;
                effects.push(ShellEffect::RefreshSettings);
                if !succeeded {
                    effects.push(ShellEffect::ShowAlert(self.localization().text(
                        "Could not change startup status. Check Windows Startup Apps settings.",
                        "无法更改启动状态，请检查 Windows 启动应用设置。",
                        "無法變更啟動狀態，請檢查 Windows 啟動應用程式設定。",
                    ).to_owned()));
                }
            }
            AppCommand::SetTheme(theme) => {
                let mut next = self.preferences.clone();
                next.theme = theme;
                self.save_preferences(next, now, &mut effects);
                effects.push(ShellEffect::RefreshSettings);
                effects.push(ShellEffect::RefreshMessages);
            }
            AppCommand::SetLanguage(language) => {
                let mut next = self.preferences.clone();
                next.language = language;
                self.save_preferences(next, now, &mut effects);
                effects.push(ShellEffect::RefreshSettings);
                effects.push(ShellEffect::RefreshMessages);
            }
            AppCommand::SetMoodsEnabled(enabled) => {
                let mut next = self.preferences.clone();
                next.experience.moods = enabled;
                self.save_preferences(next, now, &mut effects);
            }
            AppCommand::SetCelebrationEnabled(enabled) => {
                let mut next = self.preferences.clone();
                next.experience.celebration = enabled;
                if !enabled {
                    self.celebrating = false;
                }
                self.save_preferences(next, now, &mut effects);
            }
            AppCommand::PreviewCelebration => {
                if self.preferences.floating_enabled {
                    self.celebrating = true;
                    self.celebrating_until_ms = Some(now.as_millis().saturating_add(2_000));
                }
                let copy = self.localization();
                let (_, notif_effects) = self.notifications.preview_bubble(
                    copy.text("Example notification", "示例通知", "範例通知")
                        .to_owned(),
                    copy.text(
                        "Example only. Quota and reminder history are unchanged.",
                        "仅为示例，不改变真实额度及提醒记录。",
                        "僅為範例，不改變真實額度及提醒記錄。",
                    )
                    .to_owned(),
                    now,
                );
                self.translate_notification_effects(notif_effects, now, &mut effects);
            }
            AppCommand::FloatingHover(inside) => {
                self.floating_hovered = inside;
                if inside {
                    if self.snapshot.is_some()
                        && !self.tray_detail
                        && !self.menu_open
                        && self.notifications.active_bubble_id().is_none()
                    {
                        self.detail_from_floating = true;
                        self.interaction.update_pointer_inside(true);
                    }
                } else if !self.menu_open {
                    self.interaction.update_pointer_inside(false);
                }
            }
            AppCommand::FloatingPrimaryClick => {
                if self.snapshot.is_none() {
                    self.selected_settings_page = SettingsPage::Account;
                    effects.push(ShellEffect::OpenSettings(SettingsPage::Account));
                } else {
                    self.detail_from_floating = true;
                    self.tray_detail = false;
                    self.tray_locked = false;
                    self.interaction.toggle_pinned(true);
                    effects.push(ShellEffect::RuntimeRefresh);
                }
            }
            AppCommand::FloatingClose => {
                return self.handle_command(AppCommand::SetFloatingEnabled(false), now);
            }
            AppCommand::FloatingDragStart => {
                self.floating_dragging = true;
                self.celebrating = false;
                let notif_effects = self.notifications.update_environment(false, now);
                self.translate_notification_effects(notif_effects, now, &mut effects);
            }
            AppCommand::FloatingDragEnd(pos) => {
                self.floating_dragging = false;
                let mut next = self.preferences.clone();
                next.floating_x = Some(pos.x);
                next.floating_y = Some(pos.y);
                self.save_preferences(next, now, &mut effects);
            }
            AppCommand::MenuOpenChanged(open) => {
                self.menu_open = open;
                if open {
                    self.interaction.dismiss_for_context_menu();
                    self.tray_detail = false;
                    self.tray_locked = false;
                    self.detail_from_floating = false;
                    let notif_effects = self.notifications.update_environment(false, now);
                    self.translate_notification_effects(notif_effects, now, &mut effects);
                } else {
                    self.interaction.dismiss_for_context_menu();
                    if !self.floating_hovered {
                        self.interaction.update_pointer_inside(false);
                    }
                }
            }
            AppCommand::ToggleDetailLock => {
                if self.detail_from_floating {
                    self.interaction.toggle_locked_open(true);
                } else {
                    self.tray_locked = !self.tray_locked;
                }
            }
            AppCommand::DetailResizeHeight(height) => {
                let mut next = self.preferences.clone();
                next.detail_height = height.max(220.0);
                self.save_preferences(next, now, &mut effects);
            }
            AppCommand::OutsideClick { inside_app_surface } => {
                self.tray_click_gate.begin_mouse_down();
                if !inside_app_surface && self.is_detail_visible() {
                    if self.detail_from_floating {
                        self.interaction.dismiss_for_outside_interaction();
                    } else if !self.tray_locked {
                        self.tray_click_gate.outside_dismissed();
                        self.tray_detail = false;
                    }
                }
            }
            AppCommand::PointerHoverPoll {
                inside_floating_or_detail,
            } => {
                if !self.menu_open && self.detail_from_floating {
                    self.interaction
                        .update_pointer_inside(inside_floating_or_detail);
                }
            }
            AppCommand::BubbleInteractionChanged(interacting) => {
                self.notifications.set_interacting(interacting, now);
            }
            AppCommand::BubbleAction { id, token } => {
                let (kind, notif_effects) =
                    self.notifications
                        .activate_bubble(&id, token.as_deref(), now);
                self.translate_notification_effects(notif_effects, now, &mut effects);
                match kind {
                    Some(quotabar_policy::ExperienceNotificationKind::Update) => {
                        self.updates.start_install();
                        self.selected_settings_page = SettingsPage::About;
                        effects.push(ShellEffect::OpenSettings(SettingsPage::About));
                    }
                    Some(_) => {
                        if self.snapshot.is_some() {
                            self.detail_from_floating = false;
                            self.tray_detail = true;
                            effects.push(ShellEffect::RuntimeRefresh);
                        } else {
                            self.selected_settings_page = SettingsPage::Account;
                            effects.push(ShellEffect::OpenSettings(SettingsPage::Account));
                        }
                    }
                    None => {}
                }
                effects.push(ShellEffect::RefreshMessages);
            }
            AppCommand::BubbleAcknowledge { id, token } => {
                let notif_effects =
                    self.notifications
                        .acknowledge_bubble(&id, token.as_deref(), now);
                self.translate_notification_effects(notif_effects, now, &mut effects);
                effects.push(ShellEffect::RefreshMessages);
            }
            AppCommand::SystemBalloonClicked(id) => {
                let is_update = self
                    .notifications
                    .message_by_id(&id)
                    .is_some_and(|m| m.kind == quotabar_policy::ExperienceNotificationKind::Update);
                if is_update {
                    self.selected_settings_page = SettingsPage::About;
                    effects.push(ShellEffect::OpenSettings(SettingsPage::About));
                } else if self.snapshot.is_some() {
                    self.detail_from_floating = false;
                    self.tray_detail = true;
                    effects.push(ShellEffect::RuntimeRefresh);
                } else {
                    self.selected_settings_page = SettingsPage::Account;
                    effects.push(ShellEffect::OpenSettings(SettingsPage::Account));
                }
            }
            AppCommand::SystemBalloonClosed => {
                let notif_effects = self.notifications.system_balloon_closed(now);
                self.translate_notification_effects(notif_effects, now, &mut effects);
            }
            AppCommand::SetNotificationChannel { channel, enabled } => {
                let (_, notif_effects) = self.notifications.set_channel_enabled(
                    channel,
                    enabled,
                    self.preferences.experience,
                    now,
                );
                if channel == NotificationChannel::Mobile {
                    self.preferences.bark = self.notifications.bark.preferences().clone();
                    let _ = self.pref_store.save(&self.preferences);
                }
                self.translate_notification_effects(notif_effects, now, &mut effects);
                effects.push(ShellEffect::RefreshSettings);
            }
            AppCommand::ToggleNotificationRule { category, channel } => {
                let mut policy = self.notifications.policy().clone();
                if policy.enabled_channels.contains(&channel) {
                    if matches!(
                        category,
                        NotificationCategory::BankExpiring72h
                            | NotificationCategory::BankExpiring24h
                    ) {
                        let enable = policy.bank_channel_selected(channel) != Some(true);
                        policy.set_bank_channel(channel, enable);
                    } else {
                        let entry = policy.rules.entry(category).or_default();
                        if !entry.remove(&channel) {
                            entry.insert(channel);
                        }
                    }
                    let (_, notif_effects) = self.notifications.configure_policy(
                        policy,
                        self.preferences.experience,
                        now,
                    );
                    self.translate_notification_effects(notif_effects, now, &mut effects);
                }
                effects.push(ShellEffect::RefreshSettings);
            }
            AppCommand::ToggleNotificationColumn(channel) => {
                let mut policy = self.notifications.policy().clone();
                if policy.enabled_channels.contains(&channel) {
                    policy.toggle_column(channel);
                    let (_, notif_effects) = self.notifications.configure_policy(
                        policy,
                        self.preferences.experience,
                        now,
                    );
                    self.translate_notification_effects(notif_effects, now, &mut effects);
                }
                effects.push(ShellEffect::RefreshSettings);
            }
            AppCommand::SetLowThresholds(values) => {
                let mut policy = self.notifications.policy().clone();
                policy.set_low_thresholds(&values);
                let (_, notif_effects) =
                    self.notifications
                        .configure_policy(policy, self.preferences.experience, now);
                self.translate_notification_effects(notif_effects, now, &mut effects);
                effects.push(ShellEffect::RefreshSettings);
            }
            AppCommand::SetBankHours(values) => {
                let mut policy = self.notifications.policy().clone();
                policy.set_bank_hours(&values, &BTreeMap::new());
                let (_, notif_effects) =
                    self.notifications
                        .configure_policy(policy, self.preferences.experience, now);
                self.translate_notification_effects(notif_effects, now, &mut effects);
                effects.push(ShellEffect::RefreshSettings);
            }
            AppCommand::ToggleBubblePause => {
                let mut policy = self.notifications.policy().clone();
                let currently_paused = policy
                    .bubble_paused_until
                    .is_some_and(|until| until.as_millis() > now.as_millis());
                policy.bubble_paused_until = if currently_paused {
                    None
                } else {
                    Some(now.add_secs(3600))
                };
                let (_, notif_effects) =
                    self.notifications
                        .configure_policy(policy, self.preferences.experience, now);
                self.translate_notification_effects(notif_effects, now, &mut effects);
                effects.push(ShellEffect::RefreshSettings);
            }
            AppCommand::PreviewBubble => {
                let copy = self.localization();
                let (_, notif_effects) = self.notifications.preview_bubble(
                    copy.text("Example notification", "示例通知", "範例通知")
                        .to_owned(),
                    copy.text(
                        "Example only. Quota and reminder history are unchanged.",
                        "仅为示例，不改变真实额度及提醒记录。",
                        "僅為範例，不改變真實額度及提醒記錄。",
                    )
                    .to_owned(),
                    now,
                );
                self.translate_notification_effects(notif_effects, now, &mut effects);
            }
            AppCommand::SendTestNotification => {
                let copy = self.localization();
                let title = format!(
                    "QuotaBar {}",
                    copy.text("test notification", "测试通知", "測試通知")
                );
                let body = copy
                    .text(
                        "Example only — your quota and reminder history are unchanged.",
                        "这是一条示例通知，不改变真实额度及提醒记录。",
                        "這是一條範例通知，不改變真實額度及提醒記錄。",
                    )
                    .to_owned();
                let notif_effects = self
                    .notifications
                    .send_test_notification(&title, &body, now);
                self.translate_notification_effects(notif_effects, now, &mut effects);
                effects.push(ShellEffect::RefreshSettings);
            }
            AppCommand::RetryNotificationPolicy => {
                let _ = self.notifications.retry_policy(self.preferences.experience);
                effects.push(ShellEffect::RefreshSettings);
            }
            AppCommand::OpenSystemNotificationSettings => {
                effects.push(ShellEffect::OpenUrl("ms-settings:notifications".to_owned()));
            }
            AppCommand::SaveBarkKey(draft) => {
                if self.notifications.bark.save_key(&draft, now) {
                    self.preferences.bark = self.notifications.bark.preferences().clone();
                    let _ = self.pref_store.save(&self.preferences);
                }
                effects.push(ShellEffect::RefreshSettings);
            }
            AppCommand::ClearBarkKey => {
                if self.notifications.bark.clear_key(now) {
                    let (_, notif_effects) = self.notifications.set_channel_enabled(
                        NotificationChannel::Mobile,
                        false,
                        self.preferences.experience,
                        now,
                    );
                    self.translate_notification_effects(notif_effects, now, &mut effects);
                }
                self.preferences.bark = self.notifications.bark.preferences().clone();
                let _ = self.pref_store.save(&self.preferences);
                effects.push(ShellEffect::RefreshSettings);
            }
            AppCommand::SendBarkTestPush => {
                let copy = self.localization();
                let title = copy.text("QuotaBar test", "QuotaBar 测试", "QuotaBar 測試");
                let body = copy.text(
                    "This is a sample reminder. No account data is included.",
                    "这是一条示例提醒，不包含账号数据。",
                    "這是一則範例提醒，不包含帳號資料。",
                );
                let _ = self.notifications.bark.send_test(title, body, now);
                effects.push(ShellEffect::RefreshSettings);
            }
            AppCommand::RefreshBarkStatus => {
                self.notifications.bark.refresh_secret_status();
                effects.push(ShellEffect::RefreshSettings);
            }
            AppCommand::SetAutomaticUpdates(enabled) => {
                let mut next = self.preferences.clone();
                next.automatic_updates = enabled;
                self.save_preferences(next, now, &mut effects);
                if enabled {
                    self.updates.check(true, true, now);
                }
                effects.push(ShellEffect::RefreshSettings);
            }
            AppCommand::SetUpdateReminders(enabled) => {
                let mut next = self.preferences.clone();
                next.update_reminders = enabled;
                self.save_preferences(next, now, &mut effects);
                effects.push(ShellEffect::RefreshSettings);
            }
            AppCommand::CheckForUpdates => {
                self.updates
                    .check(true, self.preferences.automatic_updates, now);
                effects.push(ShellEffect::RefreshSettings);
            }
            AppCommand::InstallUpdate => {
                let _ = self.updates.start_install();
                effects.push(ShellEffect::RefreshSettings);
            }
            AppCommand::CancelUpdate => {
                self.updates.cancel_install();
                effects.push(ShellEffect::RefreshSettings);
            }
            AppCommand::SnoozeUpdate => {
                if let Some(ver) = self.updates.snooze(now) {
                    let notif_effects = self.notifications.cancel_message(&format!("update-{ver}"));
                    self.translate_notification_effects(notif_effects, now, &mut effects);
                }
                effects.push(ShellEffect::RefreshSettings);
            }
            AppCommand::SkipUpdate => {
                if let Some(ver) = self.updates.skip() {
                    let notif_effects = self.notifications.cancel_message(&format!("update-{ver}"));
                    self.translate_notification_effects(notif_effects, now, &mut effects);
                }
                effects.push(ShellEffect::RefreshSettings);
            }
            AppCommand::OpenReleaseNotes => {
                if let Some(release) = self.updates.available() {
                    effects.push(ShellEffect::OpenUrl(release.release_notes_url.clone()));
                }
            }
            AppCommand::SetBetaEnabled {
                enabled,
                confirmed_step1,
                confirmed_step2,
            } => {
                let cancelled_ver = self.updates.set_beta(enabled, |step| match step {
                    1 => confirmed_step1,
                    2 => confirmed_step2,
                    _ => false,
                });
                if let Some(ver) = cancelled_ver {
                    let notif_effects = self.notifications.cancel_message(&format!("update-{ver}"));
                    self.translate_notification_effects(notif_effects, now, &mut effects);
                }
                if self.preferences.automatic_updates {
                    self.updates.check(false, true, now);
                }
                effects.push(ShellEffect::RefreshSettings);
            }
            AppCommand::MarkMessageRead(key) => {
                let (_, notif_effects) = self.notifications.mark_message_read(&key, now);
                self.translate_notification_effects(notif_effects, now, &mut effects);
                effects.push(ShellEffect::RefreshMessages);
            }
            AppCommand::MarkAllMessagesRead => {
                let (_, notif_effects) = self.notifications.mark_all_messages_read(now);
                self.translate_notification_effects(notif_effects, now, &mut effects);
                effects.push(ShellEffect::RefreshMessages);
            }
            AppCommand::DeleteMessage(key) => {
                let _ = self.notifications.delete_message(&key);
                effects.push(ShellEffect::RefreshMessages);
            }
            AppCommand::ClearReadMessages => {
                let _ = self.notifications.clear_read_messages();
                effects.push(ShellEffect::RefreshMessages);
            }
            AppCommand::RetryMessageStorage => {
                let _ = self.notifications.retry_message_storage();
                effects.push(ShellEffect::RefreshMessages);
            }
            AppCommand::OpenMessageLatest(key) => {
                let is_update = self
                    .notifications
                    .message_history()
                    .iter()
                    .find(|r| r.key == key)
                    .is_some_and(|r| r.category == NotificationCategory::UpdateAvailable);
                let (_, notif_effects) = self.notifications.mark_message_read(&key, now);
                self.translate_notification_effects(notif_effects, now, &mut effects);
                if is_update {
                    self.selected_settings_page = SettingsPage::About;
                    effects.push(ShellEffect::OpenSettings(SettingsPage::About));
                } else if self.snapshot.is_some() {
                    self.detail_from_floating = false;
                    self.tray_detail = true;
                    effects.push(ShellEffect::RuntimeRefresh);
                } else {
                    self.selected_settings_page = SettingsPage::Account;
                    effects.push(ShellEffect::OpenSettings(SettingsPage::Account));
                }
                effects.push(ShellEffect::RefreshMessages);
            }
            AppCommand::Login => {
                self.refresh_state.begin_login();
                effects.push(ShellEffect::RuntimeLogin);
                effects.push(ShellEffect::RefreshSettings);
            }
            AppCommand::CancelLogin => {
                effects.push(ShellEffect::RuntimeCancelLogin);
            }
            AppCommand::Logout => {
                effects.push(ShellEffect::RuntimeLogout);
            }
            AppCommand::ReloadRuntime => {
                let notif_effects = self.notifications.reset_baseline(false);
                self.refresh_state = RefreshState::new();
                self.snapshot = None;
                self.tokens = None;
                self.identity = None;
                self.translate_notification_effects(notif_effects, now, &mut effects);
                effects.push(ShellEffect::RuntimeReload);
                effects.push(ShellEffect::RefreshSettings);
            }
            AppCommand::OpenExternalUrl(url) => {
                effects.push(ShellEffect::OpenUrl(url));
            }
            AppCommand::PowerStateChanged { suspended } => {
                self.sleeping = suspended;
                if suspended {
                    let mut notif_effects = self.notifications.reset_baseline(true);
                    notif_effects.extend(self.notifications.update_environment(false, now));
                    self.translate_notification_effects(notif_effects, now, &mut effects);
                } else {
                    effects.push(ShellEffect::RuntimeRefresh);
                    self.updates
                        .check(false, self.preferences.automatic_updates, now);
                }
            }
            AppCommand::SessionLockChanged { locked } => {
                self.screen_locked = locked;
                if locked {
                    let notif_effects = self.notifications.update_environment(false, now);
                    self.translate_notification_effects(notif_effects, now, &mut effects);
                }
            }
            AppCommand::SystemEnvironmentChanged { system_dark } => {
                self.system_dark = system_dark;
                effects.push(ShellEffect::RefreshSettings);
                effects.push(ShellEffect::RefreshMessages);
            }
            AppCommand::Quit => {
                if self.stopping {
                    return effects;
                }
                self.stopping = true;
                self.updates.cancel_install();
                effects.push(ShellEffect::WriteShutdownDiagnostic(
                    format_shutdown_diagnostic(self.pid, "requested"),
                ));
                effects.push(ShellEffect::HideBubble);
                effects.push(ShellEffect::ExitApplication);
                return effects;
            }
        }

        self.emit_renders(now, &mut effects);
        effects
    }

    /// Computes the current [`SettingsRenderState`] snapshot for all 5 settings pages.
    #[must_use]
    #[allow(clippy::too_many_lines)]
    pub fn settings_view_model(&self, now: UtcTimestamp) -> SettingsRenderState {
        let copy = self.localization();
        let dark = self.is_dark();
        let installed = self.updates.installed();
        let signed_in = self.identity.is_some()
            && !matches!(
                self.refresh_state.phase(),
                RefreshPhase::NeedsLogin | RefreshPhase::SigningIn
            );
        let account_name = self
            .identity
            .as_ref()
            .and_then(AccountIdentity::preferred_name)
            .unwrap_or_else(|| copy.text("No account", "暂无账户", "尚無帳號"))
            .to_owned();
        let mut account_status = phase_label(self.refresh_state.phase(), &copy).to_owned();
        if let Some(plan) = self
            .snapshot
            .as_ref()
            .and_then(|s| s.plan_type.as_deref())
            .filter(|p| !p.is_empty())
        {
            account_status.push_str(" · ");
            account_status.push_str(plan);
        }
        if let Some(t) = self.refresh_state.last_success() {
            account_status.push('\n');
            account_status.push_str(&format_hms(t, self.tz));
        }

        let mut bark_status_text =
            bark_status_label(self.notifications.bark.status(), &copy).to_owned();
        if let Some(at) = self.notifications.bark.last_operation() {
            bark_status_text.push_str(" · ");
            bark_status_text.push_str(&format_hms(at, self.tz));
        }

        let progress = self.updates.progress();
        let available_version = if progress.phase.can_cancel()
            || progress.phase == crate::updates::UpdateOperationPhase::HandingOff
        {
            progress.target_version.clone()
        } else {
            self.updates.available().map(|r| r.version.clone())
        };
        let mut update_status_text = format!(
            "{} {}",
            copy.text("Current version", "当前版本", "目前版本"),
            installed.display_version(&copy)
        );
        if let Some(ver) = &available_version {
            let is_beta = quotabar_model::ProductVersion::parse(ver).is_ok_and(|v| v.is_beta());
            let ch = if is_beta {
                copy.text("Beta", "内测版", "內測版")
            } else {
                copy.text("Stable", "正式版", "正式版")
            };
            let _ = write!(
                update_status_text,
                " · {} {ch} {ver}",
                copy.text("Available", "可用更新", "可用更新")
            );
        }
        let sub_status = self.updates.status_text(&copy);
        if !sub_status.is_empty() {
            update_status_text.push('\n');
            update_status_text.push_str(&sub_status);
        }

        let release_notes = self
            .updates
            .available()
            .and_then(|r| {
                r.release_notes
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                    .map(str::to_owned)
                    .or_else(|| r.notification_summary())
            })
            .unwrap_or_default();

        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let update_percent = progress
            .received_bytes
            .saturating_mul(100)
            .checked_div(progress.total_bytes)
            .map_or(0, |pct| pct.min(100) as u32);

        let beta_state_text = self
            .updates
            .beta_error(&copy)
            .unwrap_or_else(|| {
                if !self.updates.beta_enabled() && installed.is_beta() {
                    copy.text(
                        "Disabled. The installed beta remains until a newer stable update is available.",
                        "已关闭。当前内测版会保留，等待更新的正式版。",
                        "已關閉。目前內測版會保留，等待更新的正式版。",
                    )
                } else if self.updates.beta_enabled() {
                    copy.text("Enabled", "已开启", "已開啟")
                } else {
                    copy.text("Disabled", "已关闭", "已關閉")
                }
            })
            .to_owned();

        let bubbles_paused = self
            .notifications
            .policy()
            .bubble_paused_until
            .is_some_and(|u| u.as_millis() > now.as_millis());

        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let floating_transparency =
            self.preferences.floating_background_transparency.round() as u32;

        let stale = self
            .snapshot
            .as_ref()
            .is_some_and(|s| now.seconds_since(s.received_at) > 120.0);
        let quota_is_current = self.refresh_state.phase() == RefreshPhase::Ready && !stale;
        let mut quota_state_text = if stale {
            copy.text("Last data is stale", "上次数据已过期", "上次資料已過期")
                .to_owned()
        } else {
            phase_label(self.refresh_state.phase(), &copy).to_owned()
        };
        if let Some(snap) = &self.snapshot {
            quota_state_text.push_str(" · ");
            quota_state_text.push_str(&format_hms(snap.received_at, self.tz));
        }
        let account_overview = if signed_in {
            self.snapshot.as_ref().map(|snap| {
                build_detail_content(
                    snap,
                    self.tokens.as_ref(),
                    Some(account_name.clone()),
                    self.identity.as_ref().and_then(|i| i.avatar_url.clone()),
                    now,
                    self.display_language(),
                    self.tz,
                )
            })
        } else {
            None
        };

        SettingsRenderState {
            selected_page: self.selected_settings_page,
            dark,
            window_title: format!("QuotaBar — {}", copy.text("Settings", "设置", "設定")),
            version_badge: format!("v{}", installed.version),
            version_short: installed.version.clone(),
            display_version: installed.display_version(&copy),
            language: self.display_language(),
            language_pref: self.preferences.language.clone(),
            theme_pref: self.preferences.theme.clone(),
            account_name,
            account_status,
            signed_in,
            phase: self.refresh_state.phase(),
            primary_remaining: self.snapshot.as_ref().map(|s| s.primary.remaining_percent),
            secondary_remaining: self
                .snapshot
                .as_ref()
                .and_then(|s| s.secondary.as_ref())
                .map(|w| w.remaining_percent),
            quota_is_current,
            quota_state_text,
            account_overview,
            floating_enabled: self.preferences.floating_enabled,
            floating_transparency,
            show_quota_in_tray: self.preferences.shows_quota_information,
            launch_at_login: self.launch_at_login,
            policy_active: self.notifications.policy_active(),
            policy_load_failed: self.notifications.policy_load_failed(),
            enabled_channels: self.notifications.policy().enabled_channels.clone(),
            low_thresholds: self.notifications.policy().configured_low_thresholds(),
            bank_hours: self.notifications.policy().configured_bank_hours(),
            bubbles_paused,
            moods_enabled: self.preferences.experience.moods,
            celebration_enabled: self.preferences.experience.celebration,
            bark_enabled: self.notifications.bark.preferences().enabled,
            bark_has_key: self.notifications.bark.has_key(),
            bark_testing: self.notifications.bark.is_testing(),
            bark_status: self.notifications.bark.status(),
            bark_status_text,
            automatic_updates: self.preferences.automatic_updates,
            update_reminders: self.preferences.update_reminders,
            update_checking: self.updates.is_checking(),
            update_phase: progress.phase,
            update_percent,
            available_version,
            release_notes,
            update_status_text,
            beta_enabled: self.updates.beta_enabled(),
            beta_busy: self.updates.beta_busy(),
            beta_state_text,
        }
    }

    fn save_preferences(
        &mut self,
        prefs: AppPreferences,
        now: UtcTimestamp,
        effects: &mut Vec<ShellEffect>,
    ) {
        let validated = prefs.validated();
        if self.pref_store.save(&validated).is_err() {
            let copy = self.localization();
            effects.push(ShellEffect::ShowAlert(
                copy.text("Could not save preferences", "无法保存设置", "無法儲存設定")
                    .to_owned(),
            ));
            return;
        }
        self.preferences = validated;
        let notif_effects = self
            .notifications
            .configure_preferences(self.preferences.notifications, self.preferences.experience);
        self.translate_notification_effects(notif_effects, now, effects);
    }

    fn is_detail_visible(&self) -> bool {
        !self.menu_open
            && self.snapshot.is_some()
            && (self.tray_detail || self.interaction.should_show_detail())
    }

    fn emit_renders(&mut self, now: UtcTimestamp, effects: &mut Vec<ShellEffect>) {
        if self.stopping {
            return;
        }

        let floating_state = self.compute_floating_state(now);
        if self.last_floating.as_ref() != Some(&floating_state) {
            self.last_floating = Some(floating_state.clone());
            effects.push(ShellEffect::RenderFloating(floating_state));
        }

        let tray_state = self.compute_tray_state();
        if self.last_tray.as_ref() != Some(&tray_state) {
            self.last_tray = Some(tray_state.clone());
            effects.push(ShellEffect::RenderTray(tray_state));
        }

        let detail_state = self.compute_detail_state(now);
        let detail_visible = detail_state.visible;
        if self.last_detail.as_ref() != Some(&detail_state) {
            self.last_detail = Some(detail_state.clone());
            effects.push(ShellEffect::RenderDetail(Box::new(detail_state)));
        }

        let can_present_bubble = self.preferences.floating_enabled
            && !detail_visible
            && !self.sleeping
            && !self.screen_locked
            && !self.floating_dragging
            && !self.menu_open
            && !self.stopping;
        let env_effects = self
            .notifications
            .update_environment(can_present_bubble, now);
        self.translate_notification_effects(env_effects, now, effects);

        let diagnostic = format_standalone_diagnostic(
            self.pid,
            self.refresh_state.phase(),
            self.snapshot.is_some(),
            self.preferences.floating_enabled,
            self.preferences.floating_enabled,
            detail_visible,
        );
        if self.last_diagnostic.as_ref() != Some(&diagnostic) {
            self.last_diagnostic = Some(diagnostic.clone());
            effects.push(ShellEffect::WriteStandaloneDiagnostic(diagnostic));
        }
    }

    fn compute_floating_state(&mut self, now: UtcTimestamp) -> FloatingRenderState {
        let copy = self.localization();
        let dark = self.is_dark();
        let mood = QuotaMood::resolve(
            self.snapshot.as_ref(),
            self.refresh_state.phase() == RefreshPhase::Ready,
            now,
        );
        if mood == QuotaMood::Unavailable {
            self.celebrating = false;
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let background_alpha = ((1.0
            - self
                .preferences
                .floating_background_transparency
                .clamp(0.0, 100.0)
                / 100.0)
            * 255.0)
            .round() as u8;
        let window_alpha = if mood == QuotaMood::Unavailable {
            140
        } else {
            255
        };

        let (phase_text, rows, logical_width) = match &self.snapshot {
            Some(quota) => {
                let rows = build_floating_rows(quota, now, self.display_language(), &copy);
                let max_chars = rows
                    .iter()
                    .map(|r| {
                        r.period_label.chars().count()
                            + r.percent_text.chars().count()
                            + r.reset_text.chars().count()
                            + 4
                    })
                    .max()
                    .unwrap_or(18);
                let width = u32::try_from(max_chars)
                    .unwrap_or(18)
                    .saturating_mul(8)
                    .saturating_add(96)
                    .clamp(220, 440);
                (None, rows, width)
            }
            None => (
                Some(phase_label(self.refresh_state.phase(), &copy).to_owned()),
                Vec::new(),
                220,
            ),
        };

        let mut tooltip = format!(
            "{}\n{}",
            indicator_summary(self.snapshot.as_ref(), self.refresh_state.phase(), &copy),
            phase_label(self.refresh_state.phase(), &copy)
        );
        if self.preferences.experience.moods {
            let exp_copy = ExperienceCopy::new(self.display_language());
            tooltip.push('\n');
            tooltip.push_str(exp_copy.mood_label(mood));
        }

        #[allow(clippy::cast_possible_truncation)]
        let saved_x = self.preferences.floating_x.map(|v| v.round() as i32);
        #[allow(clippy::cast_possible_truncation)]
        let saved_y = self.preferences.floating_y.map(|v| v.round() as i32);

        FloatingRenderState {
            visible: self.preferences.floating_enabled,
            dark,
            background_alpha,
            window_alpha,
            mood: if self.celebrating && self.preferences.experience.moods {
                QuotaMood::Recovered
            } else {
                mood
            },
            show_mood_character: self.preferences.experience.moods,
            celebrating: self.celebrating,
            has_unread: self.notifications.unread_count() > 0,
            show_close_button: self.floating_hovered,
            phase_text,
            rows,
            tooltip,
            close_tooltip: copy
                .text("Close floating button", "关闭悬浮按钮", "關閉懸浮按鈕")
                .to_owned(),
            logical_width,
            logical_height: 36,
            saved_x,
            saved_y,
        }
    }

    fn compute_tray_state(&self) -> TrayRenderState {
        let copy = self.localization();
        let raw_tip = if self.preferences.shows_quota_information {
            format!(
                "{}\n{}",
                indicator_summary(self.snapshot.as_ref(), self.refresh_state.phase(), &copy),
                phase_label(self.refresh_state.phase(), &copy)
            )
        } else {
            "QuotaBar".to_owned()
        };
        let signed_in = self.identity.is_some()
            && !matches!(
                self.refresh_state.phase(),
                RefreshPhase::NeedsLogin | RefreshPhase::SigningIn
            );
        let auth_action = if signed_in {
            copy.text("Reload runtime", "重新加载运行时", "重新載入執行環境")
        } else {
            copy.text("Sign in…", "登录…", "登入…")
        };

        TrayRenderState {
            tooltip: truncate_tooltip(&raw_tip, 127),
            menu: MenuLabels {
                quota_details: copy
                    .text("Quota details", "额度详情", "額度詳情")
                    .to_owned(),
                refresh: copy.text("Refresh", "刷新", "重新整理").to_owned(),
                messages: format!(
                    "{} ({})",
                    copy.text("Messages", "消息提醒", "訊息提醒"),
                    self.notifications.unread_count()
                ),
                show_floating: copy
                    .text("Show floating button", "显示悬浮按钮", "顯示懸浮按鈕")
                    .to_owned(),
                floating_checked: self.preferences.floating_enabled,
                check_updates: copy
                    .text("Check for updates…", "检查更新…", "檢查更新…")
                    .to_owned(),
                official_website: copy
                    .text("Official website ↗", "官方网站 ↗", "官方網站 ↗")
                    .to_owned(),
                auth_action: auth_action.to_owned(),
                signed_in,
                settings: copy.text("Settings…", "设置…", "設定…").to_owned(),
                quit: copy.text("Quit", "退出", "結束").to_owned(),
            },
        }
    }

    fn compute_detail_state(&self, now: UtcTimestamp) -> DetailRenderState {
        let copy = self.localization();
        let dark = self.is_dark();
        let visible = self.is_detail_visible();
        let locked = if self.detail_from_floating {
            self.interaction.is_locked_open()
        } else {
            self.tray_locked
        };
        let account_name = self
            .identity
            .as_ref()
            .and_then(AccountIdentity::preferred_name)
            .unwrap_or("QuotaBar")
            .to_owned();
        let (content, primary_accent, secondary_accent) = match &self.snapshot {
            Some(quota) if visible => {
                let content = build_detail_content(
                    quota,
                    self.tokens.as_ref(),
                    Some(account_name.clone()),
                    self.identity.as_ref().and_then(|i| i.avatar_url.clone()),
                    now,
                    self.display_language(),
                    self.tz,
                );
                let primary_accent =
                    RgbColor::for_remaining_percent(quota.primary.remaining_percent);
                let secondary_accent = quota
                    .secondary
                    .as_ref()
                    .map(|s| RgbColor::for_remaining_percent(s.remaining_percent));
                (Some(content), primary_accent, secondary_accent)
            }
            _ => (None, RgbColor::new(46, 179, 89), None),
        };
        let account_initial = account_name
            .trim()
            .chars()
            .next()
            .map_or_else(|| "Q".to_owned(), |c| c.to_uppercase().to_string());

        DetailRenderState {
            visible,
            dark,
            locked,
            version_badge: format!("v{}", self.updates.installed().version),
            content,
            primary_accent,
            secondary_accent,
            account_name,
            account_initial,
            lock_tooltip: if locked {
                copy.unlock_detail_window().to_owned()
            } else {
                copy.lock_detail_window().to_owned()
            },
            settings_tooltip: copy.settings().to_owned(),
            resize_tooltip: copy.resize_height().to_owned(),
            tibo_tooltip: copy.tibo_x_accessibility_label().to_owned(),
            logical_height: self.preferences.detail_height,
            anchored_to_floating: self.detail_from_floating,
        }
    }

    fn translate_notification_effects(
        &mut self,
        notif_effects: Vec<NotificationEffect>,
        now: UtcTimestamp,
        out: &mut Vec<ShellEffect>,
    ) {
        let copy = self.localization();
        let dark = self.is_dark();
        for effect in notif_effects {
            match effect {
                NotificationEffect::ShowBubble(msg) => {
                    out.push(ShellEffect::ShowBubble(BubbleRenderState::from_message(
                        &msg, dark, &copy,
                    )));
                }
                NotificationEffect::HideBubble => out.push(ShellEffect::HideBubble),
                NotificationEffect::ShowSystemBalloon { id, title, body } => {
                    out.push(ShellEffect::ShowSystemBalloon { id, title, body });
                }
                NotificationEffect::Celebrate => {
                    self.celebrating = true;
                    self.celebrating_until_ms = Some(now.as_millis().saturating_add(2_000));
                }
                NotificationEffect::CancelCelebration => {
                    self.celebrating = false;
                }
            }
        }
    }
}
