//! Real Win32 DIB visual rendering & screenshot verification harness for `quotabar-win`.
//!
//! Renders every user-facing Windows surface (Floating bar, Detail card, Character bubble,
//! Message Center, and all 5 Settings pages in Light and Dark themes) through the exact same
//! `LayeredSurface` GDI/DIB rendering pipeline used at runtime, validates every PNG, and
//! optionally writes screenshots to `QUOTABAR_UI_SCREENSHOT_DIR` for CI visual inspection.

#![cfg(windows)]

use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::path::PathBuf;

use quotabar_model::{
    AllowanceSnapshot, BankResetCredit, BankResetSummary, CodexDisplayLanguage, QuotaLocalization,
    QuotaWindowSnapshot, RefreshPhase, TimeZoneOffset, TokenUsageAvailability, TokenUsageDay,
    TokenUsageSnapshot, TokenUsageSummary, UtcTimestamp,
};
use quotabar_policy::{
    MessageCenterKey, MessageCenterRecord, NotificationCategory, NotificationChannel,
    NotificationPolicyPreferences, QuotaMood,
};
use quotabar_win::notifications::BarkStatus;
use quotabar_win::png_codec::decode_png;
use quotabar_win::updates::UpdateOperationPhase;
use quotabar_win::view_model::{
    BubbleArtwork, BubbleRenderState, DetailRenderState, FloatingQuotaRow, FloatingRenderState,
    RgbColor, SettingsPage, SettingsRenderState, build_detail_content,
};
use quotabar_win::win32::bubble::render_bubble_surface;
use quotabar_win::win32::detail::render_detail_surface;
use quotabar_win::win32::dib::LayeredSurface;
use quotabar_win::win32::floating::render_floating_surface;
use quotabar_win::win32::messages::{MessagesRenderData, render_messages_surface};
use quotabar_win::win32::settings::render_settings_surface;

fn sample_now() -> UtcTimestamp {
    // 2026-04-12 06:30:00 UTC (14:30 CST)
    UtcTimestamp::from_secs(1_775_975_400)
}

fn cst_tz() -> TimeZoneOffset {
    TimeZoneOffset::from_hours(8)
}

fn sample_quota(now: UtcTimestamp) -> AllowanceSnapshot {
    AllowanceSnapshot {
        plan_type: Some("Plus".to_owned()),
        primary: QuotaWindowSnapshot {
            used_percent: 28.0,
            remaining_percent: 72,
            window_duration_mins: Some(300),
            resets_at: now.add_secs(2 * 3600 + 38 * 60),
        },
        secondary: Some(QuotaWindowSnapshot {
            used_percent: 36.0,
            remaining_percent: 64,
            window_duration_mins: Some(10_080),
            resets_at: now.add_secs(4 * 86_400 + 7 * 3600),
        }),
        credits: None,
        bank: Some(BankResetSummary {
            available_count: 3,
            credits: Some(vec![
                BankResetCredit {
                    id: Some("bank-1".to_owned()),
                    reset_type: Some("5h".to_owned()),
                    status: Some("available".to_owned()),
                    granted_at: Some(now.add_secs(-5 * 86_400)),
                    expires_at: Some(now.add_secs(36 * 3600)),
                    title: Some("5h Reset".to_owned()),
                    description: None,
                },
                BankResetCredit {
                    id: Some("bank-2".to_owned()),
                    reset_type: Some("5h".to_owned()),
                    status: Some("available".to_owned()),
                    granted_at: Some(now.add_secs(-2 * 86_400)),
                    expires_at: Some(now.add_secs(12 * 86_400)),
                    title: Some("5h Reset".to_owned()),
                    description: None,
                },
                BankResetCredit {
                    id: Some("bank-3".to_owned()),
                    reset_type: Some("5h".to_owned()),
                    status: Some("available".to_owned()),
                    granted_at: Some(now.add_secs(-86_400)),
                    expires_at: Some(now.add_secs(20 * 86_400)),
                    title: Some("5h Reset".to_owned()),
                    description: None,
                },
            ]),
        }),
        received_at: now,
    }
}

fn sample_tokens(now: UtcTimestamp, tz: TimeZoneOffset) -> TokenUsageSnapshot {
    let counts = [
        420_000_i64,
        780_000,
        1_120_000,
        590_000,
        1_540_000,
        930_000,
        1_280_000,
    ];
    let mut daily_buckets = Vec::with_capacity(counts.len());
    for (idx, &tokens) in counts.iter().enumerate() {
        let days_ago = i64::try_from(counts.len() - 1 - idx).unwrap_or(0);
        daily_buckets.push(TokenUsageDay::new(
            now.add_secs(-days_ago * 86_400),
            tokens,
            tz,
        ));
    }
    TokenUsageSnapshot {
        received_at: now,
        daily_buckets,
        summary: Some(TokenUsageSummary {
            lifetime_tokens: Some(48_600_000),
            peak_daily_tokens: Some(2_310_000),
            longest_running_turn_sec: Some(420),
            current_streak_days: Some(11),
            longest_streak_days: Some(24),
        }),
        availability: TokenUsageAvailability::Available,
    }
}

fn sample_floating(
    dark: bool,
    show_mood: bool,
    mood: QuotaMood,
    celebrating: bool,
) -> FloatingRenderState {
    FloatingRenderState {
        visible: true,
        dark,
        background_alpha: 242,
        window_alpha: 255,
        mood,
        show_mood_character: show_mood,
        celebrating,
        has_unread: true,
        show_close_button: false,
        phase_text: None,
        rows: vec![
            FloatingQuotaRow {
                period_label: "5小时".to_owned(),
                percent_text: "72%".to_owned(),
                accent: RgbColor::for_remaining_percent(72),
                reset_text: "· 2小时38分".to_owned(),
            },
            FloatingQuotaRow {
                period_label: "7天".to_owned(),
                percent_text: "64%".to_owned(),
                accent: RgbColor::for_remaining_percent(64),
                reset_text: "· 4天7小时".to_owned(),
            },
        ],
        tooltip: "QuotaBar 5h 72% · 7d 64%".to_owned(),
        close_tooltip: "隐藏悬浮条".to_owned(),
        logical_width: 280,
        logical_height: 34,
        saved_x: None,
        saved_y: None,
    }
}

fn sample_detail(dark: bool, language: CodexDisplayLanguage) -> DetailRenderState {
    let now = sample_now();
    let tz = cst_tz();
    let quota = sample_quota(now);
    let tokens = sample_tokens(now, tz);
    let content = build_detail_content(
        &quota,
        Some(&tokens),
        Some("jace@quotabar.app".to_owned()),
        None,
        now,
        language,
        tz,
    );
    DetailRenderState {
        visible: true,
        dark,
        locked: false,
        version_badge: "v2.0.0-beta.1".to_owned(),
        content: Some(content),
        primary_accent: RgbColor::for_remaining_percent(72),
        secondary_accent: Some(RgbColor::for_remaining_percent(64)),
        account_name: "jace@quotabar.app".to_owned(),
        account_initial: "J".to_owned(),
        lock_tooltip: "固定详情卡".to_owned(),
        settings_tooltip: "打开设置".to_owned(),
        resize_tooltip: "拖动调整高度".to_owned(),
        tibo_tooltip: "打开 Tibo 的 X 主页".to_owned(),
        logical_height: 600.0,
        anchored_to_floating: true,
    }
}

fn sample_bubble(artwork: BubbleArtwork, dark: bool) -> BubbleRenderState {
    match artwork {
        BubbleArtwork::Attention => BubbleRenderState {
            id: "bubble-attention".to_owned(),
            delivery_token: None,
            artwork,
            amber_accent: true,
            category_tag: "额度提醒".to_owned(),
            title: "5 小时额度偏低".to_owned(),
            body: "5 小时剩余 15%，将于 1 小时 18 分后重置。合理安排接下来的任务。".to_owned(),
            primary_label: "查看详情".to_owned(),
            acknowledge_label: "知道了".to_owned(),
            dark,
        },
        BubbleArtwork::Bank => BubbleRenderState {
            id: "bubble-bank".to_owned(),
            delivery_token: None,
            artwork,
            amber_accent: true,
            category_tag: "权益提醒".to_owned(),
            title: "1 次 Bank 额度即将到期".to_owned(),
            body: "有 1 次 5 小时重置权益将在 36 小时内过期，记得在到期前使用。".to_owned(),
            primary_label: "查看 Bank".to_owned(),
            acknowledge_label: "知道了".to_owned(),
            dark,
        },
        BubbleArtwork::Neutral => BubbleRenderState {
            id: "bubble-update".to_owned(),
            delivery_token: None,
            artwork,
            amber_accent: false,
            category_tag: "软件更新".to_owned(),
            title: "发现新版本 v2.0.0".to_owned(),
            body: "新版本已就绪，带来原生 Rust 桌面体验与完整视觉对齐。".to_owned(),
            primary_label: "立即更新".to_owned(),
            acknowledge_label: "知道了".to_owned(),
            dark,
        },
        BubbleArtwork::Recovery => BubbleRenderState {
            id: "bubble-recovery".to_owned(),
            delivery_token: None,
            artwork,
            amber_accent: false,
            category_tag: "额度更新".to_owned(),
            title: "额度已恢复满血".to_owned(),
            body: "5 小时剩余 100% · 7 天剩余 88%，可以继续安心写代码啦。".to_owned(),
            primary_label: "查看详情".to_owned(),
            acknowledge_label: "知道了".to_owned(),
            dark,
        },
    }
}

fn sample_messages(dark: bool, language: CodexDisplayLanguage) -> MessagesRenderData {
    let now_ms = sample_now().as_millis();
    let mut all_channels = BTreeSet::new();
    all_channels.insert(NotificationChannel::Bubble);
    all_channels.insert(NotificationChannel::System);
    all_channels.insert(NotificationChannel::Mobile);

    let mut desktop_center = BTreeSet::new();
    desktop_center.insert(NotificationChannel::Bubble);
    desktop_center.insert(NotificationChannel::System);

    let records = vec![
        MessageCenterRecord {
            key: MessageCenterKey::new("quota-low-5h-20", "initial", Some("epoch-1".to_owned())),
            category: NotificationCategory::QuotaLow,
            title: "5 小时额度低于 20%".to_owned(),
            body: "当前 5 小时窗口剩余 18%，预计 1 小时 42 分后重置。如需继续高强度会话可留意剩余额度。".to_owned(),
            created_at_milliseconds: now_ms - 8 * 60 * 1000,
            read_at_milliseconds: None,
            channels: all_channels.clone(),
        },
        MessageCenterRecord {
            key: MessageCenterKey::new("bank-expiring-24h", "initial", Some("epoch-1".to_owned())),
            category: NotificationCategory::BankExpiring24h,
            title: "Bank 重置权益即将到期".to_owned(),
            body: "你有 1 次 5 小时 Bank 重置权益将于 24 小时后过期，可前往 Codex 账户页面查看详情。".to_owned(),
            created_at_milliseconds: now_ms - 52 * 60 * 1000,
            read_at_milliseconds: None,
            channels: desktop_center.clone(),
        },
        MessageCenterRecord {
            key: MessageCenterKey::new("quota-recovered-5h", "initial", Some("epoch-1".to_owned())),
            category: NotificationCategory::QuotaRecovered,
            title: "5 小时额度已恢复".to_owned(),
            body: "5 小时窗口已重置至 100% 可用，7 天剩余 72%。".to_owned(),
            created_at_milliseconds: now_ms - 4 * 3600 * 1000,
            read_at_milliseconds: Some(now_ms - 3 * 3600 * 1000),
            channels: desktop_center,
        },
        MessageCenterRecord {
            key: MessageCenterKey::new("update-2.0.0", "initial", Some("epoch-1".to_owned())),
            category: NotificationCategory::UpdateAvailable,
            title: "发现新版本 v2.0.0-beta.1".to_owned(),
            body: "Windows 原生 Rust 客户端候选包已发布，包含完整视觉对齐与低内存优化。".to_owned(),
            created_at_milliseconds: now_ms - 22 * 3600 * 1000,
            read_at_milliseconds: Some(now_ms - 21 * 3600 * 1000),
            channels: all_channels,
        },
    ];

    MessagesRenderData {
        records,
        unread_count: 2,
        current_epoch: "epoch-1".to_owned(),
        storage_error: None,
        has_unpersisted: false,
        dark,
        tz: cst_tz(),
        language,
        selected_index: Some(0),
    }
}

#[allow(clippy::too_many_lines)]
fn sample_settings(
    page: SettingsPage,
    dark: bool,
    language: CodexDisplayLanguage,
) -> (SettingsRenderState, NotificationPolicyPreferences) {
    let now = sample_now();
    let tz = cst_tz();
    let copy = QuotaLocalization::new(language);
    let quota = sample_quota(now);
    let tokens = sample_tokens(now, tz);
    let overview = build_detail_content(
        &quota,
        Some(&tokens),
        Some("jace@quotabar.app".to_owned()),
        None,
        now,
        language,
        tz,
    );

    let mut enabled_channels = BTreeSet::new();
    enabled_channels.insert(NotificationChannel::Bubble);
    enabled_channels.insert(NotificationChannel::System);
    enabled_channels.insert(NotificationChannel::Mobile);

    let mut policy = NotificationPolicyPreferences {
        enabled_channels: enabled_channels.clone(),
        low_remaining_thresholds: Some(vec![30, 15, 5]),
        bank_expiry_hours: Some(vec![72, 24, 6]),
        ..Default::default()
    };
    let mut bubble_sys = BTreeSet::new();
    bubble_sys.insert(NotificationChannel::Bubble);
    bubble_sys.insert(NotificationChannel::System);
    policy.rules.insert(
        NotificationCategory::QuotaExhausted,
        enabled_channels.clone(),
    );
    policy.rules.insert(
        NotificationCategory::QuotaRecovered,
        enabled_channels.clone(),
    );
    policy
        .rules
        .insert(NotificationCategory::QuotaLow, bubble_sys.clone());
    policy.rules.insert(
        NotificationCategory::BankExpiring72h,
        enabled_channels.clone(),
    );
    policy.rules.insert(
        NotificationCategory::BankExpiring24h,
        enabled_channels.clone(),
    );
    policy
        .rules
        .insert(NotificationCategory::UpdateAvailable, bubble_sys);

    let vm = SettingsRenderState {
        selected_page: page,
        dark,
        window_title: copy
            .text("QuotaBar — Settings", "QuotaBar — 设置", "QuotaBar — 設定")
            .to_owned(),
        version_badge: "v2.0.0-beta.1".to_owned(),
        version_short: "2.0.0-beta.1".to_owned(),
        display_version: "v2.0.0-beta.1 (Beta)".to_owned(),
        language,
        language_pref: match language {
            CodexDisplayLanguage::English => "en".to_owned(),
            CodexDisplayLanguage::SimplifiedChinese => "zh-CN".to_owned(),
            CodexDisplayLanguage::TraditionalChinese => "zh-TW".to_owned(),
        },
        theme_pref: if dark { "dark" } else { "light" }.to_owned(),
        account_name: "jace@quotabar.app".to_owned(),
        account_status: copy
            .text(
                "Plus · Signed in · Updated just now",
                "Plus · 已登录 · 刚刚更新",
                "Plus · 已登入 · 剛剛更新",
            )
            .to_owned(),
        signed_in: true,
        phase: RefreshPhase::Ready,
        primary_remaining: Some(72),
        secondary_remaining: Some(64),
        quota_is_current: true,
        quota_state_text: copy.text("Up to date", "数据最新", "資料最新").to_owned(),
        account_overview: Some(overview),
        floating_enabled: true,
        floating_transparency: 12,
        show_quota_in_tray: true,
        launch_at_login: true,
        policy_active: true,
        policy_load_failed: false,
        enabled_channels,
        low_thresholds: vec![30, 15, 5],
        bank_hours: vec![72, 24, 6],
        bubbles_paused: false,
        moods_enabled: true,
        celebration_enabled: true,
        bark_enabled: true,
        bark_has_key: true,
        bark_testing: false,
        bark_status: BarkStatus::Configured,
        bark_status_text: copy.text("Configured", "已配置", "已設定").to_owned(),
        automatic_updates: true,
        update_reminders: true,
        update_checking: false,
        update_phase: UpdateOperationPhase::Downloading,
        update_percent: 58,
        available_version: Some("2.0.0".to_owned()),
        release_notes: copy
            .text(
                "Native Rust Win32 shell with complete visual alignment.",
                "原生 Rust Win32 界面，与 macOS 及 WPF 视觉完整对齐。",
                "原生 Rust Win32 介面，與 macOS 及 WPF 視覺完整對齊。",
            )
            .to_owned(),
        update_status_text: copy
            .text(
                "Downloading update v2.0.0 (58%)…",
                "正在下载更新 v2.0.0 (58%)…",
                "正在下載更新 v2.0.0 (58%)…",
            )
            .to_owned(),
        beta_enabled: true,
        beta_busy: false,
        beta_state_text: copy
            .text(
                "Currently subscribed to Beta releases.",
                "当前已加入 Beta 预览通道，可优先体验新功能。",
                "目前已加入 Beta 預覽通道，可優先體驗新功能。",
            )
            .to_owned(),
    };
    (vm, policy)
}

fn verify_and_save(
    out_dir: Option<&PathBuf>,
    filename: &str,
    surface: Option<LayeredSurface>,
) -> Result<(), String> {
    let surface = surface.ok_or_else(|| format!("render returned None for {filename}"))?;
    let png = surface
        .to_png_bytes()
        .map_err(|err| format!("PNG encoding failed for {filename}: {err}"))?;
    let decoded =
        decode_png(&png).map_err(|err| format!("PNG decode failed for {filename}: {err}"))?;
    if decoded.width == 0 || decoded.height == 0 {
        return Err(format!("empty decoded image for {filename}"));
    }
    let first = decoded.rgba.get(0..4).unwrap_or(&[0, 0, 0, 0]);
    let has_variation = decoded
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .any(|px| px.as_slice() != first);
    if !has_variation {
        return Err(format!(
            "rendered image is completely uniform for {filename}"
        ));
    }
    if let Some(dir) = out_dir {
        fs::create_dir_all(dir)
            .map_err(|err| format!("failed to create screenshot dir {}: {err}", dir.display()))?;
        let path = dir.join(filename);
        fs::write(&path, &png)
            .map_err(|err| format!("failed to write {}: {err}", path.display()))?;
    }
    Ok(())
}

#[test]
#[allow(clippy::too_many_lines)]
fn render_all_windows_ui_surfaces_and_export_screenshots() -> Result<(), String> {
    let out_dir = env::var_os("QUOTABAR_UI_SCREENSHOT_DIR").map(PathBuf::from);
    let zh = CodexDisplayLanguage::SimplifiedChinese;
    let en = CodexDisplayLanguage::English;

    // 1. Floating Bar (icon mode light/dark, mood mascot mode light/dark).
    verify_and_save(
        out_dir.as_ref(),
        "win-floating-zh-light.png",
        render_floating_surface(&sample_floating(false, false, QuotaMood::Good, false), 2.0),
    )?;
    verify_and_save(
        out_dir.as_ref(),
        "win-floating-zh-dark.png",
        render_floating_surface(&sample_floating(true, false, QuotaMood::Good, false), 2.0),
    )?;
    verify_and_save(
        out_dir.as_ref(),
        "win-floating-mood-zh-light.png",
        render_floating_surface(
            &sample_floating(false, true, QuotaMood::Recovered, true),
            2.0,
        ),
    )?;
    // Compact floating bar with close button visible + 100%/0% vibrant colors (matches real Win11 report).
    let compact_close = FloatingRenderState {
        visible: true,
        dark: false,
        background_alpha: 242,
        window_alpha: 255,
        mood: QuotaMood::Exhausted,
        show_mood_character: true,
        celebrating: false,
        has_unread: false,
        show_close_button: true,
        phase_text: None,
        rows: vec![
            FloatingQuotaRow {
                period_label: "5 小时".to_owned(),
                percent_text: "100%".to_owned(),
                accent: RgbColor::for_remaining_percent(100),
                reset_text: "· <1m".to_owned(),
            },
            FloatingQuotaRow {
                period_label: "7 天".to_owned(),
                percent_text: "0%".to_owned(),
                accent: RgbColor::for_remaining_percent(0),
                reset_text: "· <1m".to_owned(),
            },
        ],
        tooltip: "QuotaBar 5h 100% · 7d 0%".to_owned(),
        close_tooltip: "隐藏悬浮条".to_owned(),
        logical_width: 200,
        logical_height: 36,
        saved_x: None,
        saved_y: None,
    };
    verify_and_save(
        out_dir.as_ref(),
        "win-floating-close-zh-light.png",
        render_floating_surface(&compact_close, 2.0),
    )?;

    // 2. Detail Card (Light & Dark).
    verify_and_save(
        out_dir.as_ref(),
        "win-detail-zh-light.png",
        render_detail_surface(&sample_detail(false, zh), 2.0, 0),
    )?;
    verify_and_save(
        out_dir.as_ref(),
        "win-detail-zh-dark.png",
        render_detail_surface(&sample_detail(true, zh), 2.0, 0),
    )?;

    // 3. Character Notification Bubbles (Attention Light, Recovery Dark, Bank Light).
    verify_and_save(
        out_dir.as_ref(),
        "win-bubble-attention-zh-light.png",
        render_bubble_surface(&sample_bubble(BubbleArtwork::Attention, false), 2.0),
    )?;
    verify_and_save(
        out_dir.as_ref(),
        "win-bubble-recovery-zh-dark.png",
        render_bubble_surface(&sample_bubble(BubbleArtwork::Recovery, true), 2.0),
    )?;
    verify_and_save(
        out_dir.as_ref(),
        "win-bubble-bank-zh-light.png",
        render_bubble_surface(&sample_bubble(BubbleArtwork::Bank, false), 2.0),
    )?;

    // 4. Message Center (Light & Dark).
    verify_and_save(
        out_dir.as_ref(),
        "win-messages-zh-light.png",
        render_messages_surface(&sample_messages(false, zh), 920.0, 620.0, 1.5),
    )?;
    verify_and_save(
        out_dir.as_ref(),
        "win-messages-zh-dark.png",
        render_messages_surface(&sample_messages(true, zh), 920.0, 620.0, 1.5),
    )?;

    // 5. Settings — All 5 pages (Light & Dark + scrolled Reminders bottom).
    let (vm_acc_l, pol) = sample_settings(SettingsPage::Account, false, zh);
    verify_and_save(
        out_dir.as_ref(),
        "win-settings-account-zh-light.png",
        render_settings_surface(&vm_acc_l, &pol, 1100.0, 780.0, 0, 1.5),
    )?;
    let (vm_acc_d, _) = sample_settings(SettingsPage::Account, true, zh);
    verify_and_save(
        out_dir.as_ref(),
        "win-settings-account-zh-dark.png",
        render_settings_surface(&vm_acc_d, &pol, 1100.0, 780.0, 0, 1.5),
    )?;

    let (vm_disp_l, _) = sample_settings(SettingsPage::Display, false, zh);
    verify_and_save(
        out_dir.as_ref(),
        "win-settings-display-zh-light.png",
        render_settings_surface(&vm_disp_l, &pol, 1100.0, 780.0, 0, 1.5),
    )?;
    let (vm_disp_d, _) = sample_settings(SettingsPage::Display, true, zh);
    verify_and_save(
        out_dir.as_ref(),
        "win-settings-display-zh-dark.png",
        render_settings_surface(&vm_disp_d, &pol, 1100.0, 780.0, 0, 1.5),
    )?;

    let (vm_rem_l, _) = sample_settings(SettingsPage::Reminders, false, zh);
    verify_and_save(
        out_dir.as_ref(),
        "win-settings-reminders-zh-light.png",
        render_settings_surface(&vm_rem_l, &pol, 1100.0, 780.0, 0, 1.5),
    )?;
    verify_and_save(
        out_dir.as_ref(),
        "win-settings-reminders-bottom-zh-light.png",
        render_settings_surface(&vm_rem_l, &pol, 1100.0, 780.0, 760, 1.5),
    )?;
    let (vm_rem_d, _) = sample_settings(SettingsPage::Reminders, true, zh);
    verify_and_save(
        out_dir.as_ref(),
        "win-settings-reminders-zh-dark.png",
        render_settings_surface(&vm_rem_d, &pol, 1100.0, 780.0, 0, 1.5),
    )?;

    let (vm_mob_l, _) = sample_settings(SettingsPage::Mobile, false, zh);
    verify_and_save(
        out_dir.as_ref(),
        "win-settings-mobile-zh-light.png",
        render_settings_surface(&vm_mob_l, &pol, 1100.0, 780.0, 0, 1.5),
    )?;
    let (vm_mob_d, _) = sample_settings(SettingsPage::Mobile, true, en);
    verify_and_save(
        out_dir.as_ref(),
        "win-settings-mobile-en-dark.png",
        render_settings_surface(&vm_mob_d, &pol, 1100.0, 780.0, 0, 1.5),
    )?;

    let (vm_abt_l, _) = sample_settings(SettingsPage::About, false, zh);
    verify_and_save(
        out_dir.as_ref(),
        "win-settings-about-zh-light.png",
        render_settings_surface(&vm_abt_l, &pol, 1100.0, 780.0, 0, 1.5),
    )?;
    let (vm_abt_d, _) = sample_settings(SettingsPage::About, true, zh);
    verify_and_save(
        out_dir.as_ref(),
        "win-settings-about-zh-dark.png",
        render_settings_surface(&vm_abt_d, &pol, 1100.0, 780.0, 0, 1.5),
    )?;

    Ok(())
}
