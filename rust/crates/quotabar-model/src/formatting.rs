//! Countdown segmentation, reset formatting, relative intervals, and detail card presentation formatting.

use serde::{Deserialize, Serialize};

use crate::decoder::TokenUsageWindow;
use crate::localization::{CodexDisplayLanguage, QuotaLocalization};
use crate::quota::{
    AllowanceSnapshot, BankResetCredit, CreditBalance, TokenUsageAvailability, TokenUsageSnapshot,
};
use crate::time::{TimeZoneOffset, UtcTimestamp};
use crate::version::product_links;

/// Semantic role of a visual segment inside a formatted countdown string.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum QuotaCountdownSegmentRole {
    /// Ordinary surrounding text.
    Plain,
    /// Parentheses or `<` comparison punctuation.
    Punctuation,
    /// Numeric countdown digits.
    Digits,
    /// Duration unit (`d`, `h`, `m`, `天`, `小时`, `小時`).
    Unit,
    /// Past-interval suffix (`前`, ` ago`).
    Suffix,
}

/// Visual segment produced by [`QuotaCountdownSegmenter`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaCountdownSegment {
    /// Segment display text.
    pub text: String,
    /// Semantic role for typography styling.
    pub role: QuotaCountdownSegmentRole,
}

impl QuotaCountdownSegment {
    /// Creates a new segment.
    #[must_use]
    pub fn new(text: impl Into<String>, role: QuotaCountdownSegmentRole) -> Self {
        Self {
            text: text.into(),
            role,
        }
    }
}

/// Splits formatted reset and relative countdown strings into styled segments.
pub struct QuotaCountdownSegmenter;

impl QuotaCountdownSegmenter {
    /// Segments `value` into styled [`QuotaCountdownSegment`] items.
    #[must_use]
    pub fn segments(value: &str) -> Vec<QuotaCountdownSegment> {
        if let Some(reset_segments) = reset_prefix_segments(value) {
            return reset_segments;
        }
        let pairs = [("（", "）"), ("(", ")")];
        let mut best: Option<(usize, usize, usize, usize, Vec<QuotaCountdownSegment>)> = None;

        for (opening, closing) in pairs {
            if let Some(open_start) = value.rfind(opening) {
                let open_end = open_start + opening.len();
                if let Some(rel_close) = value[open_end..].find(closing) {
                    let close_start = open_end + rel_close;
                    let close_end = close_start + closing.len();
                    let interval = &value[open_end..close_start];
                    if let Some(seg) = interval_segments(interval) {
                        let replace = best
                            .as_ref()
                            .is_none_or(|(prev_start, ..)| open_start > *prev_start);
                        if replace {
                            best = Some((open_start, open_end, close_start, close_end, seg));
                        }
                    }
                }
            }
        }

        let Some((open_start, open_end, close_start, close_end, interval_segs)) = best else {
            return vec![QuotaCountdownSegment::new(
                value,
                QuotaCountdownSegmentRole::Plain,
            )];
        };

        let mut result = Vec::new();
        append_segment(
            &value[..open_start],
            QuotaCountdownSegmentRole::Plain,
            &mut result,
        );
        append_segment(
            &value[open_start..open_end],
            QuotaCountdownSegmentRole::Punctuation,
            &mut result,
        );
        for seg in interval_segs {
            append_segment(&seg.text, seg.role, &mut result);
        }
        append_segment(
            &value[close_start..close_end],
            QuotaCountdownSegmentRole::Punctuation,
            &mut result,
        );
        append_segment(
            &value[close_end..],
            QuotaCountdownSegmentRole::Plain,
            &mut result,
        );
        result
    }
}

fn reset_prefix_segments(value: &str) -> Option<Vec<QuotaCountdownSegment>> {
    // Pattern 1: ^([0-9]+)(天)([0-9]+)(小时|小時)(\s*[（(].*)$
    if let Some(res) = match_zh_reset_prefix(value) {
        return Some(res);
    }
    // Pattern 2: ^([0-9]+)(d\s+)([0-9]+)(h)(\s+\(.*)$
    match_en_reset_prefix(value).or_else(|| match_single_reset_prefix(value))
}

fn match_single_reset_prefix(value: &str) -> Option<Vec<QuotaCountdownSegment>> {
    use QuotaCountdownSegmentRole::{Digits, Plain, Punctuation, Unit};

    let digits_start = value.strip_prefix('<').unwrap_or(value);
    let (digits, rest) = take_ascii_digits(digits_start)?;
    let (unit, suffix) = ["小时", "小時", "分钟", "分鐘", "h", "m"]
        .into_iter()
        .find_map(|unit| rest.strip_prefix(unit).map(|suffix| (unit, suffix)))?;
    let trimmed = suffix.trim_start();
    if !suffix.is_empty() && !trimmed.starts_with(['(', '（']) {
        return None;
    }
    let mut segments = Vec::new();
    append_segment(
        &value[..value.len() - digits_start.len()],
        Punctuation,
        &mut segments,
    );
    append_segment(digits, Digits, &mut segments);
    append_segment(unit, Unit, &mut segments);
    append_segment(suffix, Plain, &mut segments);
    Some(segments)
}

fn match_zh_reset_prefix(value: &str) -> Option<Vec<QuotaCountdownSegment>> {
    let (d1, rest) = take_ascii_digits(value)?;
    let rest = rest.strip_prefix('天')?;
    let (d2, rest) = take_ascii_digits(rest)?;
    let (unit2, rest) = if let Some(after) = rest.strip_prefix("小时") {
        ("小时", after)
    } else {
        let after = rest.strip_prefix("小時")?;
        ("小時", after)
    };
    let trimmed = rest.trim_start_matches(char::is_whitespace);
    if !(trimmed.starts_with('（') || trimmed.starts_with('(')) {
        return None;
    }
    Some(vec![
        QuotaCountdownSegment::new(d1, QuotaCountdownSegmentRole::Digits),
        QuotaCountdownSegment::new("天", QuotaCountdownSegmentRole::Unit),
        QuotaCountdownSegment::new(d2, QuotaCountdownSegmentRole::Digits),
        QuotaCountdownSegment::new(unit2, QuotaCountdownSegmentRole::Unit),
        QuotaCountdownSegment::new(rest, QuotaCountdownSegmentRole::Plain),
    ])
}

fn match_en_reset_prefix(value: &str) -> Option<Vec<QuotaCountdownSegment>> {
    let (d1, rest) = take_ascii_digits(value)?;
    let after_d = rest.strip_prefix('d')?;
    let ws1_len = after_d.bytes().take_while(u8::is_ascii_whitespace).count();
    if ws1_len == 0 {
        return None;
    }
    let unit1 = &rest[..=ws1_len];
    let rest = &after_d[ws1_len..];
    let (d2, rest) = take_ascii_digits(rest)?;
    let rest = rest.strip_prefix('h')?;
    let ws2_len = rest.bytes().take_while(u8::is_ascii_whitespace).count();
    if ws2_len == 0 || !rest[ws2_len..].starts_with('(') {
        return None;
    }
    Some(vec![
        QuotaCountdownSegment::new(d1, QuotaCountdownSegmentRole::Digits),
        QuotaCountdownSegment::new(unit1, QuotaCountdownSegmentRole::Unit),
        QuotaCountdownSegment::new(d2, QuotaCountdownSegmentRole::Digits),
        QuotaCountdownSegment::new("h", QuotaCountdownSegmentRole::Unit),
        QuotaCountdownSegment::new(rest, QuotaCountdownSegmentRole::Plain),
    ])
}

fn take_ascii_digits(input: &str) -> Option<(&str, &str)> {
    let len = input.bytes().take_while(u8::is_ascii_digit).count();
    if len == 0 {
        return None;
    }
    Some((&input[..len], &input[len..]))
}

fn interval_segments(interval: &str) -> Option<Vec<QuotaCountdownSegment>> {
    let mut rest = interval;
    let mut segments = Vec::new();
    if let Some(after) = rest.strip_prefix('<') {
        append_segment("<", QuotaCountdownSegmentRole::Punctuation, &mut segments);
        rest = after;
    }

    let mut pair_count = 0_usize;
    while !rest.is_empty() {
        let digits_len = rest
            .char_indices()
            .take_while(|(_, ch)| ch.is_numeric())
            .last()
            .map_or(0, |(idx, ch)| idx + ch.len_utf8());
        if digits_len == 0 || digits_len >= rest.len() {
            break;
        }
        let digits = &rest[..digits_len];
        let after_digits = &rest[digits_len..];
        let mut chars = after_digits.chars();
        let unit = chars.next()?;
        if !matches!(unit, 'd' | 'h' | 'm') {
            break;
        }
        append_segment(digits, QuotaCountdownSegmentRole::Digits, &mut segments);
        append_segment(
            &after_digits[..unit.len_utf8()],
            QuotaCountdownSegmentRole::Unit,
            &mut segments,
        );
        rest = chars.as_str();
        pair_count += 1;
    }

    if pair_count == 0 {
        return None;
    }
    if !(rest.is_empty() || rest == "前" || rest == " ago") {
        return None;
    }
    append_segment(rest, QuotaCountdownSegmentRole::Suffix, &mut segments);
    Some(segments)
}

fn append_segment(
    text: &str,
    role: QuotaCountdownSegmentRole,
    segments: &mut Vec<QuotaCountdownSegment>,
) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = segments.last_mut()
        && last.role == role
    {
        last.text.push_str(text);
        return;
    }
    segments.push(QuotaCountdownSegment::new(text, role));
}

/// Formats remaining time until a quota reset timestamp.
#[derive(Debug, Clone, Copy, Default)]
pub struct QuotaResetCountdownFormatter;

impl QuotaResetCountdownFormatter {
    /// Formats the countdown from `now` until `reset` in `language`.
    #[must_use]
    #[allow(clippy::cast_possible_truncation)]
    pub fn format(
        now: UtcTimestamp,
        reset: UtcTimestamp,
        language: CodexDisplayLanguage,
    ) -> String {
        let seconds = reset.seconds_since(now).max(0.0);
        if seconds < 60.0 {
            return "<1m".to_owned();
        }
        if seconds < 3_600.0 {
            let minutes = (seconds / 60.0) as i64;
            return match language {
                CodexDisplayLanguage::SimplifiedChinese => format!("{minutes}分钟"),
                CodexDisplayLanguage::TraditionalChinese => format!("{minutes}分鐘"),
                CodexDisplayLanguage::English => format!("{minutes}m"),
            };
        }
        let hours = (seconds / 3_600.0) as i64;
        let days = hours / 24;
        let remaining_hours = hours % 24;
        match language {
            CodexDisplayLanguage::SimplifiedChinese => format!("{days}天{remaining_hours}小时"),
            CodexDisplayLanguage::TraditionalChinese => format!("{days}天{remaining_hours}小時"),
            CodexDisplayLanguage::English => format!("{days}d {remaining_hours}h"),
        }
    }
}

/// Formats compact relative time intervals (`2d3h`, `4h15m`, `12m`, `<1m`, with past suffix).
#[derive(Debug, Clone, Copy, Default)]
pub struct RelativeIntervalFormatter;

impl RelativeIntervalFormatter {
    /// Formats the relative interval from `now` to `target` in `language`.
    #[must_use]
    #[allow(clippy::cast_possible_truncation)]
    pub fn format(
        now: UtcTimestamp,
        target: UtcTimestamp,
        language: CodexDisplayLanguage,
    ) -> String {
        let interval = target.seconds_since(now);
        let total_seconds = interval.abs().floor() as i64;
        let value = if total_seconds >= 86_400 {
            let days = total_seconds / 86_400;
            let hours = (total_seconds % 86_400) / 3_600;
            format!("{days}d{hours}h")
        } else if total_seconds >= 3_600 {
            let hours = total_seconds / 3_600;
            let minutes = (total_seconds % 3_600) / 60;
            format!("{hours}h{minutes}m")
        } else if total_seconds >= 60 {
            format!("{}m", total_seconds / 60)
        } else {
            "<1m".to_owned()
        };

        if interval < 0.0 {
            format!("{value}{}", QuotaLocalization::new(language).past_suffix())
        } else {
            value
        }
    }
}

/// Two-line summary rendered in the menu bar and floating indicator.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResetIndicatorSummary {
    /// Formatted primary window indicator text.
    pub primary: String,
    /// Optional formatted secondary window indicator text.
    pub secondary: Option<String>,
    /// Primary remaining percentage (`0..=100`).
    pub primary_remaining_percent: i32,
    /// Optional secondary remaining percentage (`0..=100`).
    pub secondary_remaining_percent: Option<i32>,
}

/// Formats menu bar and floating indicator reset labels.
#[derive(Debug, Clone, Copy, Default)]
pub struct ResetFormatter;

impl ResetFormatter {
    /// Builds a [`ResetIndicatorSummary`] adapted to `max_width`.
    #[must_use]
    pub fn indicator_summary(
        snapshot: &AllowanceSnapshot,
        language: CodexDisplayLanguage,
        tz: TimeZoneOffset,
        max_width: f64,
    ) -> ResetIndicatorSummary {
        let loc = QuotaLocalization::new(language);
        let primary_label = snapshot
            .window_duration_mins()
            .map_or_else(|| loc.primary_quota_window().to_owned(), |m| loc.period(m));
        let primary = indicator_line(
            &primary_label,
            snapshot.remaining_percent(),
            snapshot.resets_at(),
            loc,
            tz,
            max_width,
        );
        let secondary = snapshot.secondary.as_ref().map(|sec| {
            indicator_line(
                loc.secondary_quota_window_value(),
                sec.remaining_percent,
                sec.resets_at,
                loc,
                tz,
                max_width,
            )
        });
        ResetIndicatorSummary {
            primary,
            secondary,
            primary_remaining_percent: snapshot.remaining_percent(),
            secondary_remaining_percent: snapshot.secondary.as_ref().map(|s| s.remaining_percent),
        }
    }

    /// Formats a single compact indicator label for the primary window.
    #[must_use]
    pub fn label(
        snapshot: &AllowanceSnapshot,
        language: CodexDisplayLanguage,
        tz: TimeZoneOffset,
        max_width: f64,
    ) -> String {
        let loc = QuotaLocalization::new(language);
        let formatted_date = format_indicator_date(snapshot.resets_at(), loc, tz, max_width);
        format!("{}% · {formatted_date}", snapshot.remaining_percent())
    }
}

fn indicator_line(
    window_label: &str,
    remaining_percent: i32,
    date: UtcTimestamp,
    loc: QuotaLocalization,
    tz: TimeZoneOffset,
    max_width: f64,
) -> String {
    let formatted_date = format_indicator_date(date, loc, tz, max_width);
    format!("{window_label} {remaining_percent}% · {formatted_date}")
}

fn format_indicator_date(
    date: UtcTimestamp,
    loc: QuotaLocalization,
    tz: TimeZoneOffset,
    max_width: f64,
) -> String {
    if max_width >= 130.0 {
        loc.format_full_indicator_date(date, tz)
    } else if max_width >= 90.0 {
        loc.format_weekday_time(date, tz)
    } else {
        QuotaLocalization::format_time_only(date, tz)
    }
}

/// Visual presentation style of a detail row value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum QuotaDetailRowValueStyle {
    /// Standard label/value text.
    Standard,
    /// Two-line countdown + timestamp value with optional accent color.
    ResetCountdown,
}

/// Single key-value row displayed in the quota detail popover.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaDetailRow {
    /// Row label.
    pub label: String,
    /// Row formatted value.
    pub value: String,
    /// Visual style of `value`.
    pub value_style: QuotaDetailRowValueStyle,
    /// Optional remaining percentage driving accent color scale.
    pub accent_remaining_percent: Option<i32>,
}

/// External information entry displayed in the detail card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaInformationEntry {
    /// Display title.
    pub title: String,
    /// Accessibility label.
    pub accessibility_label: String,
    /// Target HTTPS URL string.
    pub destination: String,
}

/// Single day column in the detail card token-usage bar chart.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaTokenUsageDay {
    /// Formatted day label.
    pub label: String,
    /// Token count for the day.
    pub tokens: i64,
    /// True when this column represents today in the active timezone.
    pub is_current_day: bool,
}

/// Formatted token-usage band presentation model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaTokenUsagePresentation {
    /// Section title.
    pub title: String,
    /// Formatted total summary or unavailable text.
    pub total_label: String,
    /// Raw total tokens in the cycle (`0` if unavailable).
    pub total_tokens: i64,
    /// Seven daily chart columns.
    pub days: Vec<QuotaTokenUsageDay>,
    /// Delay disclaimer or unavailable notice.
    pub delay_note: String,
    /// Effective availability state.
    pub availability: TokenUsageAvailability,
}

/// Quota window header bar presentation model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaWindowPresentation {
    /// Localized window label (e.g. `"5 hours"`, `"7 days"`).
    pub label: String,
    /// Remaining percentage (`0..=100`).
    pub remaining_percent: i32,
}

/// Complete formatted view model for the quota detail card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaDetailContent {
    /// Header title.
    pub title: String,
    /// Primary remaining percentage.
    pub remaining_percent: i32,
    /// Optional localized remaining summary.
    pub remaining_summary: Option<String>,
    /// Optional account display name for the footer.
    pub footer_name: Option<String>,
    /// Optional account avatar URL string for the footer.
    pub footer_avatar_url: Option<String>,
    /// Resize hint string.
    pub resize_hint: String,
    /// Information entry (Tibo on X).
    pub information_entry: QuotaInformationEntry,
    /// Optional token-usage chart band.
    pub token_usage: Option<QuotaTokenUsagePresentation>,
    /// Quota progress windows (primary + optional secondary).
    pub quota_windows: Vec<QuotaWindowPresentation>,
    /// All formatted detail rows.
    pub rows: Vec<QuotaDetailRow>,
    /// Subset of rows corresponding to window resets.
    pub window_reset_rows: Vec<QuotaDetailRow>,
    /// Subset of rows corresponding to Bank credits.
    pub bank_rows: Vec<QuotaDetailRow>,
    /// Credits summary string.
    pub credits_summary: Option<String>,
}

/// Pure formatter converting snapshots into [`QuotaDetailContent`].
#[derive(Debug, Clone, Copy, Default)]
pub struct QuotaDetailFormatter;

impl QuotaDetailFormatter {
    /// Builds complete detail card presentation content from quota and optional token usage data.
    #[must_use]
    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    pub fn content(
        snapshot: &AllowanceSnapshot,
        token_usage: Option<&TokenUsageSnapshot>,
        footer_name: Option<String>,
        footer_avatar_url: Option<String>,
        now: UtcTimestamp,
        language: CodexDisplayLanguage,
        tz: TimeZoneOffset,
    ) -> QuotaDetailContent {
        let copy = QuotaLocalization::new(language);
        let mut rows = Vec::new();

        if let Some(plan_type) = snapshot.plan_type.as_deref()
            && !plan_type.is_empty()
        {
            rows.push(QuotaDetailRow {
                label: copy.plan().to_owned(),
                value: display_plan(plan_type),
                value_style: QuotaDetailRowValueStyle::Standard,
                accent_remaining_percent: None,
            });
        }

        rows.push(QuotaDetailRow {
            label: primary_reset_label(snapshot, copy).to_owned(),
            value: display_reset(snapshot.resets_at(), now, copy, tz),
            value_style: QuotaDetailRowValueStyle::ResetCountdown,
            accent_remaining_percent: Some(snapshot.remaining_percent()),
        });

        if let Some(secondary) = &snapshot.secondary {
            rows.push(QuotaDetailRow {
                label: copy.secondary_next_reset().to_owned(),
                value: display_reset(secondary.resets_at, now, copy, tz),
                value_style: QuotaDetailRowValueStyle::ResetCountdown,
                accent_remaining_percent: Some(secondary.remaining_percent),
            });
        }

        let window_reset_rows: Vec<QuotaDetailRow> = rows
            .iter()
            .filter(|r| r.value_style == QuotaDetailRowValueStyle::ResetCountdown)
            .cloned()
            .collect();

        let bank_start = rows.len();
        if let Some(bank) = &snapshot.bank {
            rows.push(QuotaDetailRow {
                label: copy.bank_available().to_owned(),
                value: copy.bank_count(bank.available_count),
                value_style: QuotaDetailRowValueStyle::Standard,
                accent_remaining_percent: None,
            });

            let mut indexed_credits: Vec<(usize, &BankResetCredit)> = bank
                .credits
                .as_deref()
                .unwrap_or(&[])
                .iter()
                .enumerate()
                .collect();
            indexed_credits.sort_by(|(left_idx, left), (right_idx, right)| {
                match (left.expires_at, right.expires_at) {
                    (Some(l), Some(r)) => l.cmp(&r).then_with(|| left_idx.cmp(right_idx)),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => left_idx.cmp(right_idx),
                }
            });

            for (idx, (_, credit)) in indexed_credits.iter().enumerate() {
                rows.push(QuotaDetailRow {
                    label: copy.bank_expiry_label(idx + 1),
                    value: display_bank_expiry(credit, now, copy, tz),
                    value_style: QuotaDetailRowValueStyle::ResetCountdown,
                    accent_remaining_percent: bank_expiry_accent_percent(credit.expires_at, now),
                });
            }

            let known_expiry_count = indexed_credits
                .iter()
                .filter(|(_, c)| c.expires_at.is_some())
                .count();
            let available_count = usize::try_from(bank.available_count.max(0)).unwrap_or(0);
            if known_expiry_count < available_count {
                rows.push(QuotaDetailRow {
                    label: copy.bank_details().to_owned(),
                    value: copy.partial_bank_expiry_note().to_owned(),
                    value_style: QuotaDetailRowValueStyle::Standard,
                    accent_remaining_percent: None,
                });
            }
        } else {
            rows.push(QuotaDetailRow {
                label: copy.bank_available().to_owned(),
                value: copy.no_data().to_owned(),
                value_style: QuotaDetailRowValueStyle::Standard,
                accent_remaining_percent: None,
            });
        }

        let bank_rows = rows[bank_start..].to_vec();
        let credits_summary = display_credits(snapshot.credits.as_ref(), copy).to_owned();
        rows.push(QuotaDetailRow {
            label: "Credits".to_owned(),
            value: credits_summary.clone(),
            value_style: QuotaDetailRowValueStyle::Standard,
            accent_remaining_percent: None,
        });
        rows.push(QuotaDetailRow {
            label: copy.updated().to_owned(),
            value: display_freshness(snapshot.received_at, now, copy),
            value_style: QuotaDetailRowValueStyle::Standard,
            accent_remaining_percent: None,
        });

        let primary_window_label = snapshot.window_duration_mins().map_or_else(
            || copy.primary_quota_window().to_owned(),
            |m| copy.period(m),
        );
        let mut quota_windows = vec![QuotaWindowPresentation {
            label: primary_window_label,
            remaining_percent: snapshot.remaining_percent(),
        }];
        if let Some(secondary) = &snapshot.secondary {
            quota_windows.push(QuotaWindowPresentation {
                label: copy.secondary_quota_window_value().to_owned(),
                remaining_percent: secondary.remaining_percent,
            });
        }

        QuotaDetailContent {
            title: copy.title().to_owned(),
            remaining_percent: snapshot.remaining_percent(),
            remaining_summary: Some(copy.remaining_summary(snapshot.remaining_percent())),
            footer_name,
            footer_avatar_url,
            resize_hint: copy.resize_height().to_owned(),
            information_entry: QuotaInformationEntry {
                title: copy.tibo_x_title().to_owned(),
                accessibility_label: copy.tibo_x_accessibility_label().to_owned(),
                destination: product_links::TIBO_PROFILE_URL.to_owned(),
            },
            token_usage: display_token_usage(token_usage, snapshot, now, copy, tz),
            quota_windows,
            rows,
            window_reset_rows,
            bank_rows,
            credits_summary: Some(credits_summary),
        }
    }
}

fn display_plan(value: &str) -> String {
    let mut chars = value.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let mut out = String::with_capacity(value.len());
    for upper in first.to_uppercase() {
        out.push(upper);
    }
    out.push_str(chars.as_str());
    out
}

fn primary_reset_label(snapshot: &AllowanceSnapshot, copy: QuotaLocalization) -> &'static str {
    match snapshot.window_duration_mins() {
        Some(minutes) if minutes <= 300 => copy.primary_next_reset(),
        _ => copy.next_reset(),
    }
}

fn display_credits(credits: Option<&CreditBalance>, copy: QuotaLocalization) -> &str {
    let Some(credits) = credits else {
        return copy.no_data();
    };
    if credits.unlimited {
        return copy.unlimited();
    }
    if credits.has_credits {
        return credits
            .balance
            .as_deref()
            .unwrap_or_else(|| copy.available());
    }
    copy.none()
}

fn display_reset(
    date: UtcTimestamp,
    now: UtcTimestamp,
    copy: QuotaLocalization,
    tz: TimeZoneOffset,
) -> String {
    let relative = QuotaResetCountdownFormatter::format(now, date, copy.language);
    let opening = copy.opening_parenthesis().trim();
    let stamp = QuotaLocalization::format_reset_timestamp(date, tz);
    format!("{relative}\n{opening}{stamp}{}", copy.closing_parenthesis())
}

fn display_token_usage(
    token_usage: Option<&TokenUsageSnapshot>,
    allowance: &AllowanceSnapshot,
    now: UtcTimestamp,
    copy: QuotaLocalization,
    tz: TimeZoneOffset,
) -> Option<QuotaTokenUsagePresentation> {
    let token_usage = token_usage?;
    let current_day = now.start_of_day(tz);
    let display_days = TokenUsageWindow::reference_days(token_usage, allowance, now, tz);
    let placeholder_days: Vec<QuotaTokenUsageDay> = display_days
        .iter()
        .map(|day| QuotaTokenUsageDay {
            label: copy.token_usage_day_label(day.date, tz),
            tokens: 0,
            is_current_day: day.date == current_day,
        })
        .collect();

    if token_usage.availability != TokenUsageAvailability::Available {
        return Some(QuotaTokenUsagePresentation {
            title: copy.token_usage_title().to_owned(),
            total_label: copy.token_usage_unavailable().to_owned(),
            total_tokens: 0,
            days: placeholder_days,
            delay_note: copy.token_usage_unavailable().to_owned(),
            availability: token_usage.availability,
        });
    }

    let Some(cycle) = TokenUsageWindow::current_cycle(token_usage, allowance, now, tz) else {
        return Some(QuotaTokenUsagePresentation {
            title: copy.token_usage_title().to_owned(),
            total_label: copy.token_usage_unavailable().to_owned(),
            total_tokens: 0,
            days: placeholder_days,
            delay_note: copy.token_usage_unavailable().to_owned(),
            availability: TokenUsageAvailability::Unavailable,
        });
    };

    Some(QuotaTokenUsagePresentation {
        title: copy.token_usage_title().to_owned(),
        total_label: copy.token_usage_total(&copy.compact_token_count(cycle.total_tokens)),
        total_tokens: cycle.total_tokens,
        days: display_days
            .iter()
            .map(|day| QuotaTokenUsageDay {
                label: copy.token_usage_day_label(day.date, tz),
                tokens: day.tokens,
                is_current_day: day.date == current_day,
            })
            .collect(),
        delay_note: copy.token_usage_delay_note().to_owned(),
        availability: TokenUsageAvailability::Available,
    })
}

fn display_bank_expiry(
    credit: &BankResetCredit,
    now: UtcTimestamp,
    copy: QuotaLocalization,
    tz: TimeZoneOffset,
) -> String {
    let status = credit.status.as_deref().map(str::to_ascii_lowercase);
    let Some(expiry) = credit.expires_at else {
        return match status.as_deref() {
            Some("used") => format!("{} · {}", copy.no_expiry(), copy.used()),
            Some("expired") => format!("{} · {}", copy.no_expiry(), copy.expired()),
            _ => copy.no_expiry().to_owned(),
        };
    };
    let expiry_desc = display_reset(expiry, now, copy, tz);
    match status.as_deref() {
        Some("used") => format!("{expiry_desc} · {}", copy.used()),
        Some("expired") => format!("{expiry_desc} · {}", copy.expired()),
        _ if expiry <= now => format!("{expiry_desc} · {}", copy.expired()),
        _ => expiry_desc,
    }
}

fn bank_expiry_accent_percent(expires_at: Option<UtcTimestamp>, now: UtcTimestamp) -> Option<i32> {
    let expires_at = expires_at?;
    let remaining = expires_at.seconds_since(now);
    if remaining <= 3.0 * 86_400.0 {
        return Some(10);
    }
    if remaining <= 7.0 * 86_400.0 {
        return Some(49);
    }
    Some(100)
}

#[allow(clippy::cast_possible_truncation)]
fn display_freshness(
    received_at: UtcTimestamp,
    now: UtcTimestamp,
    copy: QuotaLocalization,
) -> String {
    let seconds = now.seconds_since(received_at).max(0.0);
    if seconds < 60.0 {
        return copy.just_now().to_owned();
    }
    if seconds < 3_600.0 {
        return copy.freshness_minutes((seconds / 60.0) as i64);
    }
    copy.freshness_hours((seconds / 3_600.0) as i64)
}

#[cfg(test)]
mod tests {
    use super::{
        QuotaCountdownSegment, QuotaCountdownSegmentRole, QuotaCountdownSegmenter,
        QuotaResetCountdownFormatter, RelativeIntervalFormatter,
    };
    use crate::localization::CodexDisplayLanguage;
    use crate::time::UtcTimestamp;

    #[test]
    fn countdown_segmenter_parses_zh_en_and_parenthesized_intervals() {
        let zh = QuotaCountdownSegmenter::segments("2天5小时\n（2026/12/08 10:00）");
        assert_eq!(
            zh,
            vec![
                QuotaCountdownSegment::new("2", QuotaCountdownSegmentRole::Digits),
                QuotaCountdownSegment::new("天", QuotaCountdownSegmentRole::Unit),
                QuotaCountdownSegment::new("5", QuotaCountdownSegmentRole::Digits),
                QuotaCountdownSegment::new("小时", QuotaCountdownSegmentRole::Unit),
                QuotaCountdownSegment::new(
                    "\n（2026/12/08 10:00）",
                    QuotaCountdownSegmentRole::Plain
                ),
            ]
        );

        let en = QuotaCountdownSegmenter::segments("1d 3h (2026/12/07 10:00)");
        assert_eq!(en[0].role, QuotaCountdownSegmentRole::Digits);
        assert_eq!(en[1].text, "d ");
        assert_eq!(en[2].text, "3");
        assert_eq!(en[3].text, "h");

        let rel = QuotaCountdownSegmenter::segments("Reset (<1m ago)");
        assert!(
            rel.iter()
                .any(|s| s.role == QuotaCountdownSegmentRole::Suffix && s.text == " ago")
        );
    }

    #[test]
    fn single_reset_prefix_preserves_the_second_line() {
        for (prefix, suffix, digits) in [
            ("45分钟", "\n（明天）", "45"),
            ("45分鐘", "\n（明天）", "45"),
            ("<1分钟", "\n（今天）", "1"),
            ("45m", "\n(tomorrow)", "45"),
            ("<1m", "\n(today)", "1"),
            ("2小時", "", "2"),
            ("2h", "", "2"),
        ] {
            let value = format!("{prefix}{suffix}");
            let segments = QuotaCountdownSegmenter::segments(&value);
            assert_eq!(
                segments
                    .iter()
                    .map(|segment| segment.text.as_str())
                    .collect::<String>(),
                value
            );
            assert!(segments.contains(&QuotaCountdownSegment::new(
                digits,
                QuotaCountdownSegmentRole::Digits
            )));
            if !suffix.is_empty() {
                assert_eq!(
                    segments.last(),
                    Some(&QuotaCountdownSegment::new(
                        suffix,
                        QuotaCountdownSegmentRole::Plain
                    ))
                );
            }
        }
    }

    #[test]
    fn countdown_and_relative_formatters_align() {
        let now = UtcTimestamp::from_secs(1_800_000_000);
        assert_eq!(
            QuotaResetCountdownFormatter::format(
                now,
                now.add_secs(30),
                CodexDisplayLanguage::English
            ),
            "<1m"
        );
        assert_eq!(
            QuotaResetCountdownFormatter::format(
                now,
                now.add_secs(90_000),
                CodexDisplayLanguage::SimplifiedChinese
            ),
            "1天1小时"
        );
        assert_eq!(
            RelativeIntervalFormatter::format(
                now,
                now.add_secs(-3_900),
                CodexDisplayLanguage::English
            ),
            "1h5m ago"
        );
    }
}
