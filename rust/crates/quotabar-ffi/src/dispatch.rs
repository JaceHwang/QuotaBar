//! Safe JSON DTO command dispatcher over `quotabar-model`, `quotabar-policy`,
//! `quotabar-store`, and `quotabar-runtime`.
//!
//! Strictly `unsafe_code = "deny"`.

use std::collections::BTreeMap;
use std::path::Path;

use quotabar_model::{
    AccountIdentityDecoder, AllowanceSnapshot, AttachedPanelLayout, CodexDisplayLanguage,
    CodexLanguageResolver, NotificationBubbleLayout, ProductIdentity, ProductVersion,
    QuotaColorScale, QuotaCountdownSegmenter, QuotaDetailFormatter, QuotaDetailInteractionState,
    QuotaDetailLayout, QuotaLocalization, QuotaResetCountdownFormatter, RateLimitDecoder, Rect,
    RelativeIntervalFormatter, ResetFormatter, Size, TimeZoneOffset, TokenUsageDecoder,
    TokenUsageSnapshot, TokenUsageWindow, UtcTimestamp, compat, product_links,
};
use quotabar_policy::{
    BankExpiryEvent, BarkPayload, BarkResponse, ExperienceCopy, ExperienceState,
    LegacyNotificationPreferences, MessageCenterRecord, MessageCenterRules, NotificationCategory,
    NotificationChannel, NotificationDeliverySnapshot, NotificationPolicy,
    NotificationPolicyMigration, NotificationPolicyPreferences, QuotaExperienceEngine, QuotaMood,
    QuotaObservation, QuotaWarningState, RefreshState, TrustedUpdateRelease, UpdateFeed,
    UpdateReminderPolicy, allowed_download_redirect, verify_provenance_bytes,
};
use quotabar_runtime::RestrictedHttpClient;
use quotabar_store::{
    NotificationPolicyStore, QuotaExperienceStore, QuotaWarningStore, UpdateChannelStore,
    sha256_file,
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::engines::{err_json, ok_json};

/// Dispatches a stateless/store/http operation identified by `op` with JSON payload `req_json`.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn invoke(op: &str, req_json: &str) -> String {
    match op {
        "compat.constants" => ok_json(json!({
            "macosBundleId": compat::MACOS_BUNDLE_ID,
            "dataDirName": compat::DATA_DIR_NAME,
            "macosKeychainBarkService": compat::MACOS_KEYCHAIN_BARK_SERVICE,
            "macosKeychainBarkAccount": compat::MACOS_KEYCHAIN_BARK_ACCOUNT,
            "officialWebsite": product_links::OFFICIAL_WEBSITE,
            "officialWebsiteDisplay": product_links::OFFICIAL_WEBSITE_DISPLAY,
            "repository": product_links::REPOSITORY,
            "repositoryDisplay": product_links::REPOSITORY_DISPLAY,
            "issues": product_links::ISSUES,
            "repositorySlug": product_links::REPOSITORY_SLUG,
            "updateFeedEndpoint": product_links::UPDATE_FEED_ENDPOINT,
            "tiboProfileUrl": product_links::TIBO_PROFILE_URL,
        })),
        "product.version.parse" => handle_version_parse(req_json),
        "product.version.compare" => handle_version_compare(req_json),
        "product.identity.resolve" => handle_identity_resolve(req_json),
        "language.resolve" => handle_language_resolve(req_json),
        "localization.lookup" => handle_localization_lookup(req_json),
        "color.resolve" => handle_color_resolve(req_json),
        "color.gradient_stops" => ok_json(QuotaColorScale::PROGRESS_GRADIENT_STOPS),
        "format.countdown_segments" => handle_countdown_segments(req_json),
        "format.reset_countdown" => handle_reset_countdown(req_json),
        "format.relative_interval" => handle_relative_interval(req_json),
        "format.reset_summary" => handle_reset_summary(req_json),
        "format.reset_label" => handle_reset_label(req_json),
        "format.detail_content" => handle_detail_content(req_json),
        "interaction.detail_step" => handle_interaction_step(req_json),
        "layout.detail" => handle_detail_layout(req_json),
        "layout.attached_panel" => handle_attached_panel(req_json),
        "layout.notification_bubble" => handle_notification_bubble(req_json),
        "decode.rate_limit_response" => handle_decode_rate_limit(req_json, false),
        "decode.rate_limit_notification" => handle_decode_rate_limit(req_json, true),
        "decode.quota_observation" => handle_decode_quota_observation(req_json),
        "decode.token_usage" => handle_decode_token_usage(req_json),
        "decode.token_usage_window" => handle_token_usage_window(req_json),
        "decode.token_usage_reference_days" => handle_token_usage_reference_days(req_json),
        "decode.account_identity" => handle_decode_account_identity(req_json),
        "policy.refresh_step" => handle_refresh_step(req_json),
        "policy.notification_decide" => handle_notification_decide(req_json),
        "policy.notification_migrate" => handle_notification_migrate(req_json),
        "policy.notification_normalize" => handle_notification_normalize(req_json),
        "policy.notification_snapshot_step" => handle_delivery_snapshot_step(req_json),
        "policy.experience_mood" => handle_experience_mood(req_json),
        "policy.experience_copy" => handle_experience_copy(req_json),
        "policy.experience_normalize_bank_thresholds" => handle_normalize_bank_thresholds(req_json),
        "policy.message_center_combine" => handle_message_center_combine(req_json),
        "policy.bark_validate_key" => handle_bark_validate_key(req_json),
        "policy.bark_encode" => handle_bark_encode(req_json),
        "policy.bark_classify" => handle_bark_classify(req_json),
        "policy.update_feed_select" => handle_update_feed_select(req_json),
        "policy.update_feed_version_parts" => handle_update_feed_version_parts(req_json),
        "policy.update_reminder_step" => handle_update_reminder_step(req_json),
        "policy.trusted_release_parse" => handle_trusted_release_parse(req_json),
        "policy.trusted_release_redirect_allowed" => handle_redirect_allowed(req_json),
        "policy.trusted_release_verify_provenance" => handle_verify_provenance(req_json),
        "store.notification_policy.load" => handle_policy_store_load(req_json),
        "store.notification_policy.save" => handle_policy_store_save(req_json),
        "store.warning.load" => handle_warning_store_load(req_json),
        "store.warning.save" => handle_warning_store_save(req_json),
        "store.experience.load" => handle_experience_store_load(req_json),
        "store.experience.save" => handle_experience_store_save(req_json),
        "store.update_channel.load" => handle_update_channel_load(req_json),
        "store.update_channel.read_strict" => handle_update_channel_read_strict(req_json),
        "store.update_channel.save" => handle_update_channel_save(req_json),
        "store.sha256_file" => handle_sha256_file(req_json),
        "http.bark_push" => handle_http_bark_push(req_json),
        "http.fetch_update_feed" => handle_http_fetch_update_feed(req_json),
        "http.fetch_release_metadata" => handle_http_fetch_release_metadata(req_json),
        "http.download_asset" => handle_http_download_asset(req_json),
        _ => err_json("unknown_op", &format!("Unknown FFI op: {op}")),
    }
}

fn parse_req<T: for<'de> Deserialize<'de>>(req_json: &str) -> Result<T, String> {
    serde_json::from_str(req_json).map_err(|e| err_json("invalid_request", &e.to_string()))
}

fn handle_version_parse(req_json: &str) -> String {
    #[derive(Deserialize)]
    struct Req {
        raw: String,
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    match ProductVersion::parse(&req.raw) {
        Ok(v) => ok_json(json!({
            "major": v.major,
            "minor": v.minor,
            "patch": v.patch,
            "betaNumber": v.beta,
            "isBeta": v.is_beta(),
            "numericVersion": v.numeric_version(),
            "rawValue": v.to_string(),
        })),
        Err(e) => err_json("invalid_version", &e.to_string()),
    }
}

fn handle_version_compare(req_json: &str) -> String {
    #[derive(Deserialize)]
    struct Req {
        lhs: String,
        rhs: String,
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    let (Ok(a), Ok(b)) = (
        ProductVersion::parse(&req.lhs),
        ProductVersion::parse(&req.rhs),
    ) else {
        return err_json("invalid_version", "Invalid product version");
    };
    let ord = match a.cmp(&b) {
        std::cmp::Ordering::Less => -1_i32,
        std::cmp::Ordering::Equal => 0_i32,
        std::cmp::Ordering::Greater => 1_i32,
    };
    ok_json(ord)
}

fn handle_identity_resolve(req_json: &str) -> String {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Req {
        numeric: String,
        full: Option<String>,
        provenance_json: String,
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    match ProductIdentity::resolve(
        &req.numeric,
        req.full.as_deref(),
        req.provenance_json.as_bytes(),
    ) {
        Ok(id) => ok_json(id),
        Err(e) => err_json("invalid_identity", &e.to_string()),
    }
}

fn handle_language_resolve(req_json: &str) -> String {
    #[derive(Deserialize)]
    struct Req {
        locale: String,
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    ok_json(CodexLanguageResolver::map(&req.locale))
}

fn handle_localization_lookup(req_json: &str) -> String {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Req {
        language: CodexDisplayLanguage,
        key: String,
        #[serde(default)]
        minutes: Option<i64>,
        #[serde(default)]
        percent: Option<i32>,
        #[serde(default)]
        count: Option<i64>,
        #[serde(default)]
        index: Option<usize>,
        #[serde(default)]
        hours: Option<i64>,
        #[serde(default)]
        tokens: Option<i64>,
        #[serde(default)]
        value: Option<String>,
        #[serde(default)]
        date: Option<UtcTimestamp>,
        #[serde(default)]
        tz_offset_secs: Option<i32>,
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    let loc = QuotaLocalization::new(req.language);
    let tz = TimeZoneOffset::from_offset_secs(req.tz_offset_secs.unwrap_or(0));
    let result = match req.key.as_str() {
        "localeIdentifier" => loc.locale_identifier().to_owned(),
        "title" => loc.title().to_owned(),
        "plan" => loc.plan().to_owned(),
        "quotaWindow" => loc.quota_window().to_owned(),
        "primaryQuotaWindow" => loc.primary_quota_window().to_owned(),
        "secondaryQuotaWindow" => loc.secondary_quota_window().to_owned(),
        "secondaryQuotaWindowValue" => loc.secondary_quota_window_value().to_owned(),
        "secondaryNextReset" => loc.secondary_next_reset().to_owned(),
        "nextReset" => loc.next_reset().to_owned(),
        "primaryNextReset" => loc.primary_next_reset().to_owned(),
        "resizeHeight" => loc.resize_height().to_owned(),
        "settings" => loc.settings().to_owned(),
        "officialWebsiteTitle" => loc.official_website_title().to_owned(),
        "lockDetailWindow" => loc.lock_detail_window().to_owned(),
        "unlockDetailWindow" => loc.unlock_detail_window().to_owned(),
        "checkForUpdates" => loc.check_for_updates().to_owned(),
        "reloadCompanion" => loc.reload_companion().to_owned(),
        "quitCompanion" => loc.quit_companion().to_owned(),
        "bankAvailable" => loc.bank_available().to_owned(),
        "bankExpiryLabel" => loc.bank_expiry_label(req.index.unwrap_or(1)),
        "bankDetails" => loc.bank_details().to_owned(),
        "partialBankExpiryNote" => loc.partial_bank_expiry_note().to_owned(),
        "updated" => loc.updated().to_owned(),
        "tokenUsageTitle" => loc.token_usage_title().to_owned(),
        "remainingSummary" => loc.remaining_summary(req.percent.unwrap_or(0)),
        "tokenUsageTotal" => loc.token_usage_total(req.value.as_deref().unwrap_or("")),
        "tokenUsageDelayNote" => loc.token_usage_delay_note().to_owned(),
        "tokenUsageUnavailable" => loc.token_usage_unavailable().to_owned(),
        "tokenUsageDayLabel" => {
            loc.token_usage_day_label(req.date.unwrap_or(UtcTimestamp::DISTANT_PAST), tz)
        }
        "compactTokenCount" => loc.compact_token_count(req.tokens.unwrap_or(0)),
        "tiboXTitle" => loc.tibo_x_title().to_owned(),
        "tiboXAccessibilityLabel" => loc.tibo_x_accessibility_label().to_owned(),
        "noData" => loc.no_data().to_owned(),
        "unlimited" => loc.unlimited().to_owned(),
        "available" => loc.available().to_owned(),
        "none" => loc.none().to_owned(),
        "noExpiry" => loc.no_expiry().to_owned(),
        "used" => loc.used().to_owned(),
        "expired" => loc.expired().to_owned(),
        "justNow" => loc.just_now().to_owned(),
        "openingParenthesis" => loc.opening_parenthesis().to_owned(),
        "closingParenthesis" => loc.closing_parenthesis().to_owned(),
        "pastSuffix" => loc.past_suffix().to_owned(),
        "bankCount" => loc.bank_count(req.count.unwrap_or(0)),
        "period" => loc.period(req.minutes.unwrap_or(0)),
        "freshnessMinutes" => loc.freshness_minutes(req.minutes.unwrap_or(0)),
        "freshnessHours" => loc.freshness_hours(req.hours.unwrap_or(0)),
        "formatResetTimestamp" => QuotaLocalization::format_reset_timestamp(
            req.date.unwrap_or(UtcTimestamp::DISTANT_PAST),
            tz,
        ),
        "formatFullIndicatorDate" => {
            loc.format_full_indicator_date(req.date.unwrap_or(UtcTimestamp::DISTANT_PAST), tz)
        }
        "formatWeekdayTime" => {
            loc.format_weekday_time(req.date.unwrap_or(UtcTimestamp::DISTANT_PAST), tz)
        }
        "formatTimeOnly" => {
            QuotaLocalization::format_time_only(req.date.unwrap_or(UtcTimestamp::DISTANT_PAST), tz)
        }
        other => return err_json("unknown_key", &format!("Unknown localization key: {other}")),
    };
    ok_json(result)
}

fn handle_color_resolve(req_json: &str) -> String {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Req {
        remaining_percent: i32,
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    ok_json(QuotaColorScale::components(req.remaining_percent))
}

fn handle_countdown_segments(req_json: &str) -> String {
    #[derive(Deserialize)]
    struct Req {
        value: String,
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    ok_json(QuotaCountdownSegmenter::segments(&req.value))
}

fn handle_reset_countdown(req_json: &str) -> String {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Req {
        target: UtcTimestamp,
        now: UtcTimestamp,
        language: CodexDisplayLanguage,
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    ok_json(QuotaResetCountdownFormatter::format(
        req.now,
        req.target,
        req.language,
    ))
}

fn handle_relative_interval(req_json: &str) -> String {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Req {
        date: UtcTimestamp,
        now: UtcTimestamp,
        language: CodexDisplayLanguage,
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    ok_json(RelativeIntervalFormatter::format(
        req.now,
        req.date,
        req.language,
    ))
}

fn handle_reset_summary(req_json: &str) -> String {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Req {
        snapshot: AllowanceSnapshot,
        language: CodexDisplayLanguage,
        tz_offset_secs: i32,
        max_width: f64,
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    let tz = TimeZoneOffset::from_offset_secs(req.tz_offset_secs);
    ok_json(ResetFormatter::indicator_summary(
        &req.snapshot,
        req.language,
        tz,
        req.max_width,
    ))
}

fn handle_reset_label(req_json: &str) -> String {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Req {
        snapshot: AllowanceSnapshot,
        language: CodexDisplayLanguage,
        tz_offset_secs: i32,
        max_width: f64,
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    let tz = TimeZoneOffset::from_offset_secs(req.tz_offset_secs);
    ok_json(ResetFormatter::label(
        &req.snapshot,
        req.language,
        tz,
        req.max_width,
    ))
}

fn handle_detail_content(req_json: &str) -> String {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Req {
        snapshot: AllowanceSnapshot,
        #[serde(default)]
        token_usage: Option<TokenUsageSnapshot>,
        #[serde(default)]
        footer_name: Option<String>,
        #[serde(default)]
        footer_avatar_url: Option<String>,
        now: UtcTimestamp,
        language: CodexDisplayLanguage,
        tz_offset_secs: i32,
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    let tz = TimeZoneOffset::from_offset_secs(req.tz_offset_secs);
    ok_json(QuotaDetailFormatter::content(
        &req.snapshot,
        req.token_usage.as_ref(),
        req.footer_name,
        req.footer_avatar_url,
        req.now,
        req.language,
        tz,
    ))
}

fn handle_interaction_step(req_json: &str) -> String {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Req {
        state: QuotaDetailInteractionState,
        action: String,
        #[serde(default)]
        pointer_inside: bool,
    }
    let mut req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    match req.action.as_str() {
        "updatePointerInside" => req.state.update_pointer_inside(req.pointer_inside),
        "togglePinned" => req.state.toggle_pinned(req.pointer_inside),
        "toggleLockedOpen" => req.state.toggle_locked_open(req.pointer_inside),
        "dismissForOutsideInteraction" => req.state.dismiss_for_outside_interaction(),
        "dismissForContextMenu" => req.state.dismiss_for_context_menu(),
        "reset" => req.state.reset(),
        "query" => {}
        other => {
            return err_json(
                "unknown_action",
                &format!("Unknown interaction action: {other}"),
            );
        }
    }
    ok_json(json!({
        "state": req.state,
        "isPinned": req.state.is_pinned(),
        "isLockedOpen": req.state.is_locked_open(),
        "shouldShowDetail": req.state.should_show_detail(),
    }))
}

#[allow(clippy::too_many_lines)]
fn handle_detail_layout(req_json: &str) -> String {
    #[derive(Deserialize)]
    #[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
    enum Req {
        HeaderFrames {
            bounds: Rect,
            title_width: f64,
            version_badge_width: f64,
            lock_button_width: f64,
            secondary_quota_visible: bool,
        },
        InformationFrames {
            bounds: Rect,
            token_usage_visible: bool,
            secondary_quota_visible: bool,
        },
        RowAreaFrame {
            bounds: Rect,
            token_usage_visible: bool,
            secondary_quota_visible: bool,
        },
        FooterFrame {
            bounds: Rect,
        },
        MinimumResizableHeight {
            token_usage_visible: bool,
            secondary_quota_visible: bool,
        },
        ContentHeightForRows {
            row_count: usize,
            token_usage_visible: bool,
            secondary_quota_visible: bool,
        },
        ContentHeight {
            row_content_height: f64,
            token_usage_visible: bool,
            secondary_quota_visible: bool,
        },
        Frame {
            indicator_frame: Rect,
            row_content_height: f64,
            visible_frame: Rect,
            token_usage_visible: bool,
            secondary_quota_visible: bool,
            #[serde(default)]
            requested_height: Option<f64>,
        },
        HoverBridgeFrame {
            indicator_frame: Rect,
            detail_frame: Rect,
        },
        TitleWidth {
            intrinsic_width: f64,
            fitting_width: f64,
        },
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    match req {
        Req::HeaderFrames {
            bounds,
            title_width,
            version_badge_width,
            lock_button_width,
            secondary_quota_visible,
        } => ok_json(QuotaDetailLayout::header_frames(
            bounds,
            title_width,
            version_badge_width,
            lock_button_width,
            secondary_quota_visible,
        )),
        Req::InformationFrames {
            bounds,
            token_usage_visible,
            secondary_quota_visible,
        } => ok_json(QuotaDetailLayout::information_frames(
            bounds,
            token_usage_visible,
            secondary_quota_visible,
        )),
        Req::RowAreaFrame {
            bounds,
            token_usage_visible,
            secondary_quota_visible,
        } => ok_json(QuotaDetailLayout::row_area_frame(
            bounds,
            token_usage_visible,
            secondary_quota_visible,
        )),
        Req::FooterFrame { bounds } => ok_json(QuotaDetailLayout::footer_frame(bounds)),
        Req::MinimumResizableHeight {
            token_usage_visible,
            secondary_quota_visible,
        } => ok_json(QuotaDetailLayout::minimum_resizable_height(
            token_usage_visible,
            secondary_quota_visible,
        )),
        Req::ContentHeightForRows {
            row_count,
            token_usage_visible,
            secondary_quota_visible,
        } => ok_json(QuotaDetailLayout::content_height_for_rows(
            row_count,
            token_usage_visible,
            secondary_quota_visible,
        )),
        Req::ContentHeight {
            row_content_height,
            token_usage_visible,
            secondary_quota_visible,
        } => ok_json(QuotaDetailLayout::content_height(
            row_content_height,
            token_usage_visible,
            secondary_quota_visible,
        )),
        Req::Frame {
            indicator_frame,
            row_content_height,
            visible_frame,
            token_usage_visible,
            secondary_quota_visible,
            requested_height,
        } => ok_json(QuotaDetailLayout::frame(
            indicator_frame,
            row_content_height,
            visible_frame,
            token_usage_visible,
            secondary_quota_visible,
            requested_height,
        )),
        Req::HoverBridgeFrame {
            indicator_frame,
            detail_frame,
        } => ok_json(QuotaDetailLayout::hover_bridge_frame(
            indicator_frame,
            detail_frame,
        )),
        Req::TitleWidth {
            intrinsic_width,
            fitting_width,
        } => ok_json(QuotaDetailLayout::title_width(
            intrinsic_width,
            fitting_width,
        )),
    }
}

fn handle_attached_panel(req_json: &str) -> String {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Req {
        indicator_frame: Rect,
        panel_size: Size,
        visible_frame: Rect,
        screen_margin: f64,
        control_gap: f64,
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    ok_json(AttachedPanelLayout::frame(
        req.indicator_frame,
        req.panel_size,
        req.visible_frame,
        req.screen_margin,
        req.control_gap,
    ))
}

fn handle_notification_bubble(req_json: &str) -> String {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Req {
        anchor: Rect,
        work_area: Rect,
        size: Size,
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    ok_json(NotificationBubbleLayout::place(
        req.anchor,
        req.work_area,
        req.size,
    ))
}

fn handle_decode_rate_limit(req_json: &str, notification: bool) -> String {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Req {
        raw_json: String,
        received_at: UtcTimestamp,
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    let result = if notification {
        RateLimitDecoder::decode_notification(req.raw_json.as_bytes(), req.received_at)
    } else {
        RateLimitDecoder::decode_response(req.raw_json.as_bytes(), req.received_at)
    };
    match result {
        Ok(snapshot) => ok_json(snapshot),
        Err(err) => err_json(
            match err {
                quotabar_model::RateLimitDecodingError::InvalidJson => "invalid_json",
                quotabar_model::RateLimitDecodingError::MissingCodexBucket => {
                    "missing_codex_bucket"
                }
                quotabar_model::RateLimitDecodingError::MissingUsedPercent => {
                    "missing_used_percent"
                }
                quotabar_model::RateLimitDecodingError::MissingResetTime => "missing_reset_time",
                quotabar_model::RateLimitDecodingError::InvalidNumber => "invalid_number",
            },
            &err.to_string(),
        ),
    }
}

fn handle_decode_quota_observation(req_json: &str) -> String {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Req {
        raw_json: String,
        epoch: String,
        sequence: i64,
        received_at: UtcTimestamp,
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    match QuotaObservation::decode(
        req.raw_json.as_bytes(),
        req.epoch,
        req.sequence,
        req.received_at,
    ) {
        Ok(obs) => ok_json(obs),
        Err(err) => err_json("quota_observation_decode_error", &err.to_string()),
    }
}

fn handle_decode_token_usage(req_json: &str) -> String {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Req {
        raw_json: String,
        received_at: UtcTimestamp,
        tz_offset_secs: i32,
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    let tz = TimeZoneOffset::from_offset_secs(req.tz_offset_secs);
    match TokenUsageDecoder::decode_response(req.raw_json.as_bytes(), req.received_at, tz) {
        Ok(usage) => ok_json(usage),
        Err(err) => err_json(
            match err {
                quotabar_model::TokenUsageDecodingError::InvalidJson => "invalid_json",
                quotabar_model::TokenUsageDecodingError::InvalidDate => "invalid_date",
                quotabar_model::TokenUsageDecodingError::InvalidTokens => "invalid_tokens",
                quotabar_model::TokenUsageDecodingError::Unsupported => "unsupported",
                quotabar_model::TokenUsageDecodingError::Unavailable => "unavailable",
                quotabar_model::TokenUsageDecodingError::InvalidNumber => "invalid_number",
            },
            &err.to_string(),
        ),
    }
}

fn handle_token_usage_window(req_json: &str) -> String {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Req {
        snapshot: TokenUsageSnapshot,
        allowance: AllowanceSnapshot,
        now: UtcTimestamp,
        tz_offset_secs: i32,
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    let tz = TimeZoneOffset::from_offset_secs(req.tz_offset_secs);
    ok_json(TokenUsageWindow::current_cycle(
        &req.snapshot,
        &req.allowance,
        req.now,
        tz,
    ))
}

fn handle_token_usage_reference_days(req_json: &str) -> String {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Req {
        snapshot: TokenUsageSnapshot,
        allowance: AllowanceSnapshot,
        now: UtcTimestamp,
        tz_offset_secs: i32,
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    let tz = TimeZoneOffset::from_offset_secs(req.tz_offset_secs);
    ok_json(TokenUsageWindow::reference_days(
        &req.snapshot,
        &req.allowance,
        req.now,
        tz,
    ))
}

fn handle_decode_account_identity(req_json: &str) -> String {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Req {
        raw_json: String,
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    match AccountIdentityDecoder::decode_response(req.raw_json.as_bytes()) {
        Ok(id) => ok_json(id),
        Err(err) => err_json(
            match err {
                quotabar_model::AccountIdentityDecodingError::InvalidJson => "invalid_json",
                quotabar_model::AccountIdentityDecodingError::MissingAccount => "missing_account",
            },
            &err.to_string(),
        ),
    }
}

fn handle_refresh_step(req_json: &str) -> String {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Req {
        #[serde(default)]
        state: RefreshState,
        action: String,
        #[serde(default)]
        at: Option<UtcTimestamp>,
        #[serde(default)]
        success: bool,
        #[serde(default)]
        method: Option<String>,
        #[serde(default)]
        message: Option<String>,
    }
    let mut req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    let at = req.at.unwrap_or(UtcTimestamp::DISTANT_PAST);
    let mut should_refresh = None;
    match req.action.as_str() {
        "beginLogin" => req.state.begin_login(),
        "receivedQuota" => req.state.received_quota(at),
        "loginCompleted" => req.state.login_completed(req.success),
        "receiveError" => req.state.receive_error(
            req.method.as_deref().unwrap_or(""),
            req.message.as_deref().unwrap_or(""),
            at,
        ),
        "shouldRefresh" => should_refresh = Some(req.state.should_refresh(at)),
        other => {
            return err_json(
                "unknown_action",
                &format!("Unknown refresh action: {other}"),
            );
        }
    }
    ok_json(json!({
        "state": req.state,
        "phase": req.state.phase(),
        "lastSuccess": req.state.last_success(),
        "shouldRefresh": should_refresh,
    }))
}

fn handle_notification_decide(req_json: &str) -> String {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Req {
        category: NotificationCategory,
        channel: NotificationChannel,
        preferences: NotificationPolicyPreferences,
        now: UtcTimestamp,
        #[serde(default)]
        threshold_value: Option<i32>,
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    ok_json(NotificationPolicy::decision(
        req.category,
        req.channel,
        &req.preferences,
        req.now,
        req.threshold_value,
    ))
}

fn handle_notification_migrate(req_json: &str) -> String {
    let legacy: LegacyNotificationPreferences = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    ok_json(NotificationPolicyMigration::migrate(legacy))
}

fn handle_notification_normalize(req_json: &str) -> String {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Req {
        values: Vec<i32>,
        min: i32,
        max: i32,
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    ok_json(NotificationPolicyPreferences::normalize(
        &req.values,
        req.min,
        req.max,
    ))
}

fn handle_delivery_snapshot_step(req_json: &str) -> String {
    #[derive(Deserialize)]
    #[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
    enum Req {
        Create {
            category: NotificationCategory,
            preferences: NotificationPolicyPreferences,
            now: UtcTimestamp,
            #[serde(default)]
            threshold_value: Option<i32>,
        },
        Restrict {
            snapshot: NotificationDeliverySnapshot,
            preferences: NotificationPolicyPreferences,
            now: UtcTimestamp,
        },
        Allows {
            snapshot: NotificationDeliverySnapshot,
            channel: NotificationChannel,
            preferences: NotificationPolicyPreferences,
            now: UtcTimestamp,
        },
        RecordAccepted {
            snapshot: NotificationDeliverySnapshot,
            channel: NotificationChannel,
        },
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    match req {
        Req::Create {
            category,
            preferences,
            now,
            threshold_value,
        } => ok_json(NotificationDeliverySnapshot::new(
            category,
            &preferences,
            now,
            threshold_value,
        )),
        Req::Restrict {
            mut snapshot,
            preferences,
            now,
        } => {
            snapshot.restrict(&preferences, now);
            ok_json(snapshot)
        }
        Req::Allows {
            snapshot,
            channel,
            preferences,
            now,
        } => ok_json(snapshot.allows(channel, &preferences, now)),
        Req::RecordAccepted {
            mut snapshot,
            channel,
        } => {
            snapshot.record_accepted(channel);
            ok_json(snapshot)
        }
    }
}

fn handle_experience_mood(req_json: &str) -> String {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Req {
        quota: Option<AllowanceSnapshot>,
        ready: bool,
        now: UtcTimestamp,
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    ok_json(QuotaMood::resolve(req.quota.as_ref(), req.ready, req.now))
}

fn handle_experience_copy(req_json: &str) -> String {
    #[derive(Deserialize)]
    #[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
    enum Req {
        MoodLabel {
            language: CodexDisplayLanguage,
            mood: QuotaMood,
        },
        Period {
            language: CodexDisplayLanguage,
            minutes: Option<i64>,
        },
        RecoveryBody {
            language: CodexDisplayLanguage,
            quota: AllowanceSnapshot,
        },
        BankBody {
            language: CodexDisplayLanguage,
            events: Vec<BankExpiryEvent>,
            tz_offset_secs: i32,
        },
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    match req {
        Req::MoodLabel { language, mood } => {
            ok_json(ExperienceCopy::new(language).mood_label(mood))
        }
        Req::Period { language, minutes } => ok_json(ExperienceCopy::new(language).period(minutes)),
        Req::RecoveryBody { language, quota } => {
            ok_json(ExperienceCopy::new(language).recovery_body(&quota))
        }
        Req::BankBody {
            language,
            events,
            tz_offset_secs,
        } => ok_json(
            ExperienceCopy::new(language)
                .bank_body(&events, TimeZoneOffset::from_offset_secs(tz_offset_secs)),
        ),
    }
}

fn handle_normalize_bank_thresholds(req_json: &str) -> String {
    #[derive(Deserialize)]
    struct Req {
        values: Vec<i32>,
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    ok_json(QuotaExperienceEngine::normalize_bank_thresholds(
        &req.values,
    ))
}

fn handle_message_center_combine(req_json: &str) -> String {
    #[derive(Deserialize)]
    struct Req {
        existing: Vec<MessageCenterRecord>,
        incoming: Vec<MessageCenterRecord>,
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    let mut existing_map = BTreeMap::new();
    for rec in req.existing {
        existing_map.insert(rec.key.clone(), rec);
    }
    let mut incoming_map = BTreeMap::new();
    for rec in req.incoming {
        incoming_map.insert(rec.key.clone(), rec);
    }
    let combined = MessageCenterRules::combine(&existing_map, &incoming_map);
    ok_json(MessageCenterRules::sorted_records(&combined))
}

fn handle_bark_validate_key(req_json: &str) -> String {
    #[derive(Deserialize)]
    struct Req {
        key: String,
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    ok_json(BarkPayload::is_valid_device_key(&req.key))
}

fn handle_bark_encode(req_json: &str) -> String {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Req {
        device_key: String,
        title: String,
        body: String,
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    match BarkPayload::encode(&req.device_key, &req.title, &req.body) {
        Ok(bytes) => match String::from_utf8(bytes) {
            Ok(text) => ok_json(text),
            Err(e) => err_json("invalid_utf8", &e.to_string()),
        },
        Err(e) => err_json("bark_payload_error", &e.to_string()),
    }
}

fn handle_bark_classify(req_json: &str) -> String {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Req {
        status_code: u16,
        body: String,
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    ok_json(BarkResponse::classify(req.status_code, req.body.as_bytes()))
}

fn handle_update_feed_select(req_json: &str) -> String {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Req {
        raw_json: String,
        platform: String,
        current: String,
        os: String,
        allow_beta: bool,
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    match UpdateFeed::select(
        req.raw_json.as_bytes(),
        &req.platform,
        &req.current,
        &req.os,
        req.allow_beta,
    ) {
        Ok(selection) => ok_json(selection),
        Err(err) => err_json(
            match err {
                quotabar_policy::UpdateFeedError::TooLarge => "too_large",
                quotabar_policy::UpdateFeedError::Corrupt => "corrupt",
            },
            &err.to_string(),
        ),
    }
}

fn handle_update_feed_version_parts(req_json: &str) -> String {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Req {
        value: String,
        allow_two_parts: bool,
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    match UpdateFeed::version_parts(&req.value, req.allow_two_parts) {
        Ok(parts) => ok_json(parts),
        Err(e) => err_json("corrupt", &e.to_string()),
    }
}

fn handle_update_reminder_step(req_json: &str) -> String {
    #[derive(Deserialize)]
    #[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
    enum Req {
        ShouldNotify {
            policy: UpdateReminderPolicy,
            version: String,
            now: UtcTimestamp,
        },
        RecordNotification {
            policy: UpdateReminderPolicy,
            version: String,
            attempted: UpdateReminderPolicy,
        },
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    match req {
        Req::ShouldNotify {
            policy,
            version,
            now,
        } => ok_json(policy.should_notify(&version, now)),
        Req::RecordNotification {
            mut policy,
            version,
            attempted,
        } => {
            policy.record_notification(version, &attempted);
            ok_json(policy)
        }
    }
}

fn handle_trusted_release_parse(req_json: &str) -> String {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Req {
        release_json: String,
        tag_json: String,
        version: String,
        platform: String,
        current_version: String,
        allow_beta: bool,
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    match TrustedUpdateRelease::parse(
        &req.release_json,
        &req.tag_json,
        &req.version,
        &req.platform,
        &req.current_version,
        req.allow_beta,
    ) {
        Ok(rel) => ok_json(rel),
        Err(e) => err_json("invalid_release", &e.to_string()),
    }
}

fn handle_redirect_allowed(req_json: &str) -> String {
    #[derive(Deserialize)]
    struct Req {
        url: String,
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    ok_json(allowed_download_redirect(&req.url))
}

fn handle_verify_provenance(req_json: &str) -> String {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Req {
        raw_json: String,
        release: TrustedUpdateRelease,
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    match verify_provenance_bytes(req.raw_json.as_bytes(), &req.release) {
        Ok(()) => ok_json(true),
        Err(e) => err_json("invalid_provenance", &e.to_string()),
    }
}

fn handle_policy_store_load(req_json: &str) -> String {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Req {
        path: String,
        #[serde(default)]
        legacy: Option<LegacyNotificationPreferences>,
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    let mut store = NotificationPolicyStore::new(req.path);
    match store.load_or_migrate(req.legacy) {
        Ok(prefs) => ok_json(json!({
            "preferences": prefs,
            "corrupted": store.corrupted(),
        })),
        Err(e) => err_json("store_error", &e.to_string()),
    }
}

fn handle_policy_store_save(req_json: &str) -> String {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Req {
        path: String,
        preferences: NotificationPolicyPreferences,
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    let mut store = NotificationPolicyStore::new(req.path);
    match store.save(&req.preferences) {
        Ok(()) => ok_json(true),
        Err(e) => err_json("store_error", &e.to_string()),
    }
}

fn handle_warning_store_load(req_json: &str) -> String {
    #[derive(Deserialize)]
    struct Req {
        path: String,
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    let store = QuotaWarningStore::new(req.path);
    ok_json(store.load())
}

fn handle_warning_store_save(req_json: &str) -> String {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Req {
        path: String,
        state: QuotaWarningState,
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    let mut store = QuotaWarningStore::new(req.path);
    match store.save(&req.state) {
        Ok(()) => ok_json(true),
        Err(e) => err_json("store_error", &e.to_string()),
    }
}

fn handle_experience_store_load(req_json: &str) -> String {
    #[derive(Deserialize)]
    struct Req {
        path: String,
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    let mut store = QuotaExperienceStore::new(req.path);
    let state = store.load();
    ok_json(json!({
        "state": state,
        "corrupted": store.corrupted(),
    }))
}

fn handle_experience_store_save(req_json: &str) -> String {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Req {
        path: String,
        state: ExperienceState,
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    let mut store = QuotaExperienceStore::new(req.path);
    match store.save(&req.state) {
        Ok(()) => ok_json(true),
        Err(e) => err_json("store_error", &e.to_string()),
    }
}

fn handle_update_channel_load(req_json: &str) -> String {
    #[derive(Deserialize)]
    struct Req {
        path: String,
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    let store = UpdateChannelStore::new(req.path);
    ok_json(store.load())
}

fn handle_update_channel_read_strict(req_json: &str) -> String {
    #[derive(Deserialize)]
    struct Req {
        path: String,
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    let store = UpdateChannelStore::new(req.path);
    match store.read_strict() {
        Ok(val) => ok_json(val),
        Err(e) => err_json("store_error", &e.to_string()),
    }
}

fn handle_update_channel_save(req_json: &str) -> String {
    #[derive(Deserialize)]
    struct Req {
        path: String,
        enabled: bool,
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    let mut store = UpdateChannelStore::new(req.path);
    match store.save(req.enabled) {
        Ok(()) => ok_json(true),
        Err(e) => err_json("store_error", &e.to_string()),
    }
}

fn handle_sha256_file(req_json: &str) -> String {
    #[derive(Deserialize)]
    struct Req {
        path: String,
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    match sha256_file(Path::new(&req.path)) {
        Ok(hex) => ok_json(hex),
        Err(e) => err_json("io_error", &e.to_string()),
    }
}

fn handle_http_bark_push(req_json: &str) -> String {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Req {
        #[serde(default = "default_bark_endpoint")]
        endpoint: String,
        payload_json: String,
        #[serde(default)]
        allow_insecure_loopback: bool,
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    let client = if req.allow_insecure_loopback {
        RestrictedHttpClient::with_insecure_loopback()
    } else {
        RestrictedHttpClient::new()
    };
    ok_json(client.send_bark_push(&req.endpoint, req.payload_json.as_bytes()))
}

fn default_bark_endpoint() -> String {
    "https://api.day.app/push".to_owned()
}

fn handle_http_fetch_update_feed(req_json: &str) -> String {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Req {
        #[serde(default = "default_update_feed_endpoint")]
        endpoint: String,
        #[serde(default)]
        etag: Option<String>,
        #[serde(default)]
        cached_body: Option<String>,
        platform: String,
        current_version: String,
        os_version: String,
        allow_beta: bool,
        #[serde(default)]
        allow_insecure_loopback: bool,
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    let client = if req.allow_insecure_loopback {
        RestrictedHttpClient::with_insecure_loopback()
    } else {
        RestrictedHttpClient::new()
    };
    match client.fetch_update_feed(
        &req.endpoint,
        req.etag.as_deref(),
        req.cached_body.as_deref().map(str::as_bytes),
        &req.platform,
        &req.current_version,
        &req.os_version,
        req.allow_beta,
    ) {
        Ok(res) => ok_json(json!({
            "status": res.status,
            "etag": res.etag,
            "rawBody": String::from_utf8_lossy(&res.raw_body),
            "selection": res.selection,
        })),
        Err(e) => err_json("http_error", &e.to_string()),
    }
}

fn default_update_feed_endpoint() -> String {
    product_links::UPDATE_FEED_ENDPOINT.to_owned()
}

fn handle_http_fetch_release_metadata(req_json: &str) -> String {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Req {
        url: String,
        limit: u64,
        #[serde(default)]
        allow_insecure_loopback: bool,
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    let client = if req.allow_insecure_loopback {
        RestrictedHttpClient::with_insecure_loopback()
    } else {
        RestrictedHttpClient::new()
    };
    match client.fetch_release_metadata(&req.url, req.limit) {
        Ok(bytes) => ok_json(String::from_utf8_lossy(&bytes).into_owned()),
        Err(e) => err_json("http_error", &e.to_string()),
    }
}

fn handle_http_download_asset(req_json: &str) -> String {
    download_asset(req_json, None, |_| {})
}

pub(crate) fn download_asset(
    req_json: &str,
    cancel: Option<&quotabar_runtime::DownloadCancellation>,
    mut progress: impl FnMut(u64),
) -> String {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Req {
        asset: quotabar_policy::UpdateAsset,
        destination: String,
        #[serde(default)]
        allow_insecure_loopback: bool,
    }
    let req: Req = match parse_req(req_json) {
        Ok(r) => r,
        Err(e) => return e,
    };
    let client = if req.allow_insecure_loopback {
        RestrictedHttpClient::with_insecure_loopback()
    } else {
        RestrictedHttpClient::new()
    };
    let mut final_bytes = 0_u64;
    let destination = Path::new(&req.destination);
    let mut on_progress = |received| {
        final_bytes = received;
        progress(received);
    };
    let result = if let Some(cancel) = cancel {
        client.download_asset_interruptible(&req.asset, destination, cancel, &mut on_progress)
    } else {
        client.download_asset(&req.asset, destination, None, &mut on_progress)
    };
    match result {
        Ok(()) => ok_json(json!({ "received": final_bytes })),
        Err(e) => err_json("http_error", &e.to_string()),
    }
}

/// Ensures `Value` and `BTreeMap` stay cleanly imported without warnings if expanded later.
const _: fn() = || {
    let _: Option<Value> = None;
    let _: Option<BTreeMap<String, String>> = None;
};
