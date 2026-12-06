//! Trilingual localization (`zh-CN`, `zh-TW`, `en`), language resolution, and date/count labels.

use serde::{Deserialize, Serialize};

use crate::time::{CivilDateTime, TimeZoneOffset, UtcTimestamp};

/// Supported display languages shared by macOS and Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CodexDisplayLanguage {
    /// Simplified Chinese (`zh-CN`).
    #[serde(rename = "zh-CN", alias = "simplifiedChinese")]
    SimplifiedChinese,
    /// Traditional Chinese (`zh-TW`).
    #[serde(rename = "zh-TW", alias = "traditionalChinese")]
    TraditionalChinese,
    /// English (`en`).
    #[serde(rename = "en", alias = "english")]
    English,
}

/// Supported interface color themes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CodexInterfaceTheme {
    /// Light interface appearance.
    Light,
    /// Dark interface appearance.
    Dark,
}

/// Maps arbitrary OS locale identifiers (`zh_Hans_CN`, `zh-Hant-TW`, `en-US`, etc.) to
/// [`CodexDisplayLanguage`].
pub struct CodexLanguageResolver;

impl CodexLanguageResolver {
    /// Maps a BCP-47 / POSIX locale identifier into one of the three supported display languages.
    #[must_use]
    pub fn map(locale_identifier: &str) -> CodexDisplayLanguage {
        let normalized = locale_identifier
            .trim()
            .replace('_', "-")
            .to_ascii_lowercase();
        let components: Vec<&str> = normalized.split('-').filter(|s| !s.is_empty()).collect();
        if components.first().copied() != Some("zh") {
            return CodexDisplayLanguage::English;
        }
        if components.contains(&"hant") {
            return CodexDisplayLanguage::TraditionalChinese;
        }
        if components.contains(&"hans") {
            return CodexDisplayLanguage::SimplifiedChinese;
        }
        if components
            .iter()
            .any(|part| matches!(*part, "tw" | "hk" | "mo"))
        {
            return CodexDisplayLanguage::TraditionalChinese;
        }
        CodexDisplayLanguage::SimplifiedChinese
    }
}

/// Localized copy and formatting helpers for `QuotaBar` UI surfaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QuotaLocalization {
    /// Active display language.
    pub language: CodexDisplayLanguage,
}

impl QuotaLocalization {
    /// Creates a localization helper for `language`.
    #[must_use]
    pub const fn new(language: CodexDisplayLanguage) -> Self {
        Self { language }
    }

    /// Selects a localized string across English, Simplified Chinese, and Traditional Chinese.
    #[must_use]
    pub const fn text<'a>(&self, en: &'a str, zh: &'a str, tw: &'a str) -> &'a str {
        match self.language {
            CodexDisplayLanguage::English => en,
            CodexDisplayLanguage::SimplifiedChinese => zh,
            CodexDisplayLanguage::TraditionalChinese => tw,
        }
    }

    /// Locale identifier string corresponding to `language`.
    #[must_use]
    pub const fn locale_identifier(&self) -> &'static str {
        match self.language {
            CodexDisplayLanguage::SimplifiedChinese => "zh_CN",
            CodexDisplayLanguage::TraditionalChinese => "zh_TW",
            CodexDisplayLanguage::English => "en_US_POSIX",
        }
    }

    /// Detail card title.
    #[must_use]
    pub const fn title(&self) -> &'static str {
        self.text("Codex quota", "Codex 剩余额度", "Codex 剩餘額度")
    }

    /// Plan row label.
    #[must_use]
    pub const fn plan(&self) -> &'static str {
        self.text("Plan", "套餐", "方案")
    }

    /// Quota window label.
    #[must_use]
    pub const fn quota_window(&self) -> &'static str {
        self.text("Quota window", "额度周期", "額度週期")
    }

    /// Primary quota window default value (`5 hours`).
    #[must_use]
    pub const fn primary_quota_window(&self) -> &'static str {
        self.text("5 hours", "5 小时", "5 小時")
    }

    /// Secondary quota window row label (`7 days`).
    #[must_use]
    pub const fn secondary_quota_window(&self) -> &'static str {
        self.text(
            "Quota window (7 days)",
            "额度周期（7天）",
            "額度週期（7天）",
        )
    }

    /// Secondary quota window value (`7 days`).
    #[must_use]
    pub const fn secondary_quota_window_value(&self) -> &'static str {
        self.text("7 days", "7 天", "7 天")
    }

    /// Secondary next reset label (`7 days`).
    #[must_use]
    pub const fn secondary_next_reset(&self) -> &'static str {
        self.text("Next reset (7 days)", "下次重置（7天）", "下次重設（7天）")
    }

    /// Generic next reset label.
    #[must_use]
    pub const fn next_reset(&self) -> &'static str {
        self.text("Next reset", "下次重置", "下次重設")
    }

    /// Primary next reset label (`5 hours`).
    #[must_use]
    pub const fn primary_next_reset(&self) -> &'static str {
        self.text(
            "Next reset (5 hours)",
            "下次重置（5小时）",
            "下次重設（5小時）",
        )
    }

    /// Resize height hint label.
    #[must_use]
    pub const fn resize_height(&self) -> &'static str {
        self.text("Adjust height", "调整高度", "調整高度")
    }

    /// Settings action label.
    #[must_use]
    pub const fn settings(&self) -> &'static str {
        self.text("Settings", "设置", "設定")
    }

    /// Official website link title in About settings.
    #[must_use]
    pub const fn official_website_title(&self) -> &'static str {
        self.text("Official website ↗", "官方网站 ↗", "官方網站 ↗")
    }

    /// Lock detail window label.
    #[must_use]
    pub const fn lock_detail_window(&self) -> &'static str {
        self.text("Keep popover open", "固定浮窗", "固定浮窗")
    }

    /// Unlock detail window label.
    #[must_use]
    pub const fn unlock_detail_window(&self) -> &'static str {
        self.text("Stop keeping popover open", "取消固定浮窗", "取消固定浮窗")
    }

    /// Check for updates action label.
    #[must_use]
    pub const fn check_for_updates(&self) -> &'static str {
        self.text("Check for Updates", "检查更新", "檢查更新")
    }

    /// Reload action label.
    #[must_use]
    pub const fn reload_companion(&self) -> &'static str {
        self.text("Reload", "重新加载", "重新載入")
    }

    /// Quit application action label.
    #[must_use]
    pub const fn quit_companion(&self) -> &'static str {
        self.text("Quit App", "退出应用", "結束應用程式")
    }

    /// Bank available resets label.
    #[must_use]
    pub const fn bank_available(&self) -> &'static str {
        self.text("Bank resets available", "Bank 可用重置", "Bank 可用重設")
    }

    /// Bank item expiry label (1-indexed).
    #[must_use]
    pub fn bank_expiry_label(&self, index: usize) -> String {
        match self.language {
            CodexDisplayLanguage::SimplifiedChinese => format!("Bank {index}到期时间"),
            CodexDisplayLanguage::TraditionalChinese => format!("Bank {index}到期時間"),
            CodexDisplayLanguage::English => format!("Bank {index} expires"),
        }
    }

    /// Bank details row label.
    #[must_use]
    pub const fn bank_details(&self) -> &'static str {
        self.text("Bank details", "Bank 明细", "Bank 詳情")
    }

    /// Partial bank expiry disclosure note.
    #[must_use]
    pub const fn partial_bank_expiry_note(&self) -> &'static str {
        self.text(
            "Some credits have no expiry details",
            "部分权益未提供到期时间",
            "部分權益未提供到期時間",
        )
    }

    /// Data freshness label.
    #[must_use]
    pub const fn updated(&self) -> &'static str {
        self.text("Updated", "数据更新", "資料更新")
    }

    /// Token usage band title.
    #[must_use]
    pub const fn token_usage_title(&self) -> &'static str {
        self.text("Token usage", "Token 用量", "Token 用量")
    }

    /// Formatted remaining percentage summary.
    #[must_use]
    pub fn remaining_summary(&self, percent: i32) -> String {
        match self.language {
            CodexDisplayLanguage::SimplifiedChinese => format!("剩余 {percent}%"),
            CodexDisplayLanguage::TraditionalChinese => format!("剩餘 {percent}%"),
            CodexDisplayLanguage::English => format!("Remaining {percent}%"),
        }
    }

    /// Formatted token usage cycle total.
    #[must_use]
    pub fn token_usage_total(&self, tokens: &str) -> String {
        match self.language {
            CodexDisplayLanguage::SimplifiedChinese => format!("本周期总计 {tokens} tokens"),
            CodexDisplayLanguage::TraditionalChinese => format!("本週期總計 {tokens} tokens"),
            CodexDisplayLanguage::English => format!("Current period total {tokens} tokens"),
        }
    }

    /// Token usage delay disclaimer.
    #[must_use]
    pub const fn token_usage_delay_note(&self) -> &'static str {
        self.text(
            "Usage data may be delayed by up to 6 hours",
            "使用数据最多可能延迟 6 小时",
            "使用資料最多可能延遲 6 小時",
        )
    }

    /// Token usage unavailable placeholder.
    #[must_use]
    pub const fn token_usage_unavailable(&self) -> &'static str {
        self.text(
            "Current-period token usage is unavailable",
            "本周期 Token 用量暂不可用",
            "本週期 Token 用量暫不可用",
        )
    }

    /// Formats a calendar day label for the token usage bar chart (`"MMM d"` in English, `"M月d日"` in Chinese).
    #[must_use]
    pub fn token_usage_day_label(&self, date: UtcTimestamp, tz: TimeZoneOffset) -> String {
        let civil = date.to_civil(tz);
        match self.language {
            CodexDisplayLanguage::English => {
                format!("{} {}", short_month_en(civil.month), civil.day)
            }
            CodexDisplayLanguage::SimplifiedChinese | CodexDisplayLanguage::TraditionalChinese => {
                format!("{}月{}日", civil.month, civil.day)
            }
        }
    }

    /// Formats a token count in compact notation (`K` / `M` / `B`) with up to 2 decimal places.
    #[must_use]
    #[allow(clippy::cast_precision_loss)]
    pub fn compact_token_count(&self, tokens: i64) -> String {
        let (value, suffix) = if tokens >= 1_000_000_000 {
            (tokens as f64 / 1_000_000_000.0, "B")
        } else if tokens >= 1_000_000 {
            (tokens as f64 / 1_000_000.0, "M")
        } else if tokens >= 1_000 {
            (tokens as f64 / 1_000.0, "K")
        } else {
            return tokens.to_string();
        };
        format!("{}{suffix}", format_decimal_max_2(value))
    }

    /// Tibo on X link title.
    #[must_use]
    pub const fn tibo_x_title(&self) -> &'static str {
        self.text("Tibo on X", "Tibo 的 X 动态", "Tibo 的 X 動態")
    }

    /// Tibo on X accessibility label.
    #[must_use]
    pub const fn tibo_x_accessibility_label(&self) -> &'static str {
        self.text(
            "Open Tibo's X profile in the browser",
            "在浏览器中打开 Tibo 的 X 主页",
            "在瀏覽器中開啟 Tibo 的 X 主頁",
        )
    }

    /// Missing data placeholder.
    #[must_use]
    pub const fn no_data(&self) -> &'static str {
        self.text("No data", "暂无数据", "暫無資料")
    }

    /// Unlimited credits label.
    #[must_use]
    pub const fn unlimited(&self) -> &'static str {
        self.text("Unlimited", "无限", "無限")
    }

    /// Available credits label.
    #[must_use]
    pub const fn available(&self) -> &'static str {
        self.text("Available", "可用", "可用")
    }

    /// No credits label.
    #[must_use]
    pub const fn none(&self) -> &'static str {
        self.text("None", "无", "無")
    }

    /// Missing bank expiry label.
    #[must_use]
    pub const fn no_expiry(&self) -> &'static str {
        self.text("No expiry provided", "未提供到期时间", "未提供到期時間")
    }

    /// Used bank credit status label.
    #[must_use]
    pub const fn used(&self) -> &'static str {
        self.text("Used", "已使用", "已使用")
    }

    /// Expired bank credit status label.
    #[must_use]
    pub const fn expired(&self) -> &'static str {
        self.text("Expired", "已过期", "已過期")
    }

    /// Freshness label for under 60 seconds.
    #[must_use]
    pub const fn just_now(&self) -> &'static str {
        self.text("Just now", "刚刚", "剛剛")
    }

    /// Opening parenthesis for inline detail timestamps.
    #[must_use]
    pub const fn opening_parenthesis(&self) -> &'static str {
        match self.language {
            CodexDisplayLanguage::English => " (",
            CodexDisplayLanguage::SimplifiedChinese | CodexDisplayLanguage::TraditionalChinese => {
                "（"
            }
        }
    }

    /// Closing parenthesis for inline detail timestamps.
    #[must_use]
    pub const fn closing_parenthesis(&self) -> &'static str {
        match self.language {
            CodexDisplayLanguage::English => ")",
            CodexDisplayLanguage::SimplifiedChinese | CodexDisplayLanguage::TraditionalChinese => {
                "）"
            }
        }
    }

    /// Suffix for past relative intervals.
    #[must_use]
    pub const fn past_suffix(&self) -> &'static str {
        match self.language {
            CodexDisplayLanguage::English => " ago",
            CodexDisplayLanguage::SimplifiedChinese | CodexDisplayLanguage::TraditionalChinese => {
                "前"
            }
        }
    }

    /// Formatted bank reset count.
    #[must_use]
    pub fn bank_count(&self, count: i64) -> String {
        match self.language {
            CodexDisplayLanguage::SimplifiedChinese | CodexDisplayLanguage::TraditionalChinese => {
                format!("{count} 次")
            }
            CodexDisplayLanguage::English => {
                let unit = if count == 1 { "reset" } else { "resets" };
                format!("{count} {unit}")
            }
        }
    }

    /// Formats a quota window duration given in minutes (`days` / `hours` / `minutes`).
    #[must_use]
    pub fn period(&self, minutes: i64) -> String {
        if minutes % 1_440 == 0 {
            return self.duration(minutes / 1_440, "天", "天", "day");
        }
        if minutes % 60 == 0 {
            return self.duration(minutes / 60, "小时", "小時", "hour");
        }
        self.duration(minutes, "分钟", "分鐘", "minute")
    }

    /// Formats freshness in minutes ago.
    #[must_use]
    pub fn freshness_minutes(&self, minutes: i64) -> String {
        match self.language {
            CodexDisplayLanguage::SimplifiedChinese => format!("{minutes} 分钟前"),
            CodexDisplayLanguage::TraditionalChinese => format!("{minutes} 分鐘前"),
            CodexDisplayLanguage::English => {
                let unit = if minutes == 1 { "minute" } else { "minutes" };
                format!("{minutes} {unit} ago")
            }
        }
    }

    /// Formats freshness in hours ago.
    #[must_use]
    pub fn freshness_hours(&self, hours: i64) -> String {
        match self.language {
            CodexDisplayLanguage::SimplifiedChinese => format!("{hours} 小时前"),
            CodexDisplayLanguage::TraditionalChinese => format!("{hours} 小時前"),
            CodexDisplayLanguage::English => {
                let unit = if hours == 1 { "hour" } else { "hours" };
                format!("{hours} {unit} ago")
            }
        }
    }

    /// Formats a reset timestamp as `yyyy/MM/dd HH:mm`.
    #[must_use]
    pub fn format_reset_timestamp(date: UtcTimestamp, tz: TimeZoneOffset) -> String {
        let c = date.to_civil(tz);
        format!(
            "{:04}/{:02}/{:02} {:02}:{:02}",
            c.year, c.month, c.day, c.hour, c.minute
        )
    }

    /// Formats an indicator timestamp using full detail format (`MMM d, HH:mm` / `M月d日 HH:mm`).
    #[must_use]
    pub fn format_full_indicator_date(&self, date: UtcTimestamp, tz: TimeZoneOffset) -> String {
        let c = date.to_civil(tz);
        match self.language {
            CodexDisplayLanguage::English => format!(
                "{} {}, {:02}:{:02}",
                short_month_en(c.month),
                c.day,
                c.hour,
                c.minute
            ),
            CodexDisplayLanguage::SimplifiedChinese | CodexDisplayLanguage::TraditionalChinese => {
                format!("{}月{}日 {:02}:{:02}", c.month, c.day, c.hour, c.minute)
            }
        }
    }

    /// Formats a medium indicator timestamp (`EEE HH:mm`).
    #[must_use]
    pub fn format_weekday_time(&self, date: UtcTimestamp, tz: TimeZoneOffset) -> String {
        let c = date.to_civil(tz);
        format!("{} {:02}:{:02}", self.short_weekday(c), c.hour, c.minute)
    }

    /// Formats a compact indicator timestamp (`HH:mm`).
    #[must_use]
    pub fn format_time_only(date: UtcTimestamp, tz: TimeZoneOffset) -> String {
        let c = date.to_civil(tz);
        format!("{:02}:{:02}", c.hour, c.minute)
    }

    const fn short_weekday(self, c: CivilDateTime) -> &'static str {
        let idx = c.weekday_sun0();
        match self.language {
            CodexDisplayLanguage::English => match idx {
                0 => "Sun",
                1 => "Mon",
                2 => "Tue",
                3 => "Wed",
                4 => "Thu",
                5 => "Fri",
                _ => "Sat",
            },
            CodexDisplayLanguage::SimplifiedChinese => match idx {
                0 => "周日",
                1 => "周一",
                2 => "周二",
                3 => "周三",
                4 => "周四",
                5 => "周五",
                _ => "周六",
            },
            CodexDisplayLanguage::TraditionalChinese => match idx {
                0 => "週日",
                1 => "週一",
                2 => "週二",
                3 => "週三",
                4 => "週四",
                5 => "週五",
                _ => "週六",
            },
        }
    }

    fn duration(self, value: i64, simplified: &str, traditional: &str, english: &str) -> String {
        match self.language {
            CodexDisplayLanguage::SimplifiedChinese => format!("{value} {simplified}"),
            CodexDisplayLanguage::TraditionalChinese => format!("{value} {traditional}"),
            CodexDisplayLanguage::English => {
                let suffix = if value == 1 { "" } else { "s" };
                format!("{value} {english}{suffix}")
            }
        }
    }
}

const fn short_month_en(month: u32) -> &'static str {
    match month {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "May",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Oct",
        11 => "Nov",
        _ => "Dec",
    }
}

fn format_decimal_max_2(value: f64) -> String {
    let rounded = (value * 100.0).round() / 100.0;
    let formatted = format!("{rounded:.2}");
    let trimmed = formatted.trim_end_matches('0').trim_end_matches('.');
    trimmed.to_owned()
}

#[cfg(test)]
mod tests {
    use super::{CodexDisplayLanguage, CodexLanguageResolver, QuotaLocalization};

    #[test]
    fn language_resolver_maps_variants() {
        assert_eq!(
            CodexLanguageResolver::map("zh-CN"),
            CodexDisplayLanguage::SimplifiedChinese
        );
        assert_eq!(
            CodexLanguageResolver::map("zh_Hans_SG"),
            CodexDisplayLanguage::SimplifiedChinese
        );
        assert_eq!(
            CodexLanguageResolver::map("zh-TW"),
            CodexDisplayLanguage::TraditionalChinese
        );
        assert_eq!(
            CodexLanguageResolver::map("zh_Hant_HK"),
            CodexDisplayLanguage::TraditionalChinese
        );
        assert_eq!(
            CodexLanguageResolver::map("en-US"),
            CodexDisplayLanguage::English
        );
        assert_eq!(
            CodexLanguageResolver::map("ja-JP"),
            CodexDisplayLanguage::English
        );
    }

    #[test]
    fn compact_token_count_formats_cleanly() {
        let loc = QuotaLocalization::new(CodexDisplayLanguage::English);
        assert_eq!(loc.compact_token_count(999), "999");
        assert_eq!(loc.compact_token_count(1_500), "1.5K");
        assert_eq!(loc.compact_token_count(2_000_000), "2M");
        assert_eq!(loc.compact_token_count(1_250_000_000), "1.25B");
    }
}
