//! Pure quota low-threshold and exhaustion cross-line warning detector.

use std::collections::{BTreeMap, BTreeSet};

use quotabar_model::{QuotaWindowSnapshot, UtcTimestamp};
use serde::{Deserialize, Serialize};

use crate::experience::{ObservationSource, QuotaObservation};
use crate::notification_policy::NotificationCategory;

/// Persisted warning state for a single quota window (`"primary"` or `"secondary"`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuotaWarningPeriodState {
    /// Fixed reset anchor timestamp for this quota cycle.
    #[serde(rename = "resetAnchor", alias = "ResetAnchor")]
    pub reset_anchor: UtcTimestamp,
    /// Duration of this quota window in minutes.
    #[serde(rename = "windowMinutes", alias = "WindowMinutes")]
    pub window_minutes: i64,
    /// Optional per-level consumed low thresholds for this cycle (absent in legacy 1.x receipts).
    #[serde(
        rename = "consumedThresholds",
        alias = "ConsumedThresholds",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub consumed_thresholds: Option<Vec<i32>>,
    /// Whether any low warning was already consumed in this cycle.
    #[serde(rename = "lowNotified", alias = "LowNotified", default)]
    pub low_notified: bool,
    /// Whether exhaustion was already notified in this cycle.
    #[serde(rename = "exhaustionNotified", alias = "ExhaustionNotified", default)]
    pub exhaustion_notified: bool,
    /// Monotonic exhaustion incident counter within this cycle.
    #[serde(alias = "Incident", default)]
    pub incident: i32,
}

impl QuotaWarningPeriodState {
    /// Creates a fresh period state anchored at `reset_anchor` and `window_minutes`.
    #[must_use]
    pub const fn new(reset_anchor: UtcTimestamp, window_minutes: i64) -> Self {
        Self {
            reset_anchor,
            window_minutes,
            consumed_thresholds: None,
            low_notified: false,
            exhaustion_notified: false,
            incident: 0,
        }
    }
}

/// Persisted warning engine state (`schema = 1`, at most 2 periods).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuotaWarningState {
    /// Schema version (`1`).
    #[serde(default = "default_schema", alias = "Schema")]
    pub schema: i32,
    /// Active account/session epoch.
    #[serde(default, alias = "Epoch")]
    pub epoch: String,
    /// Active plan type string.
    #[serde(default, alias = "Plan")]
    pub plan: String,
    /// Optional dynamic low-threshold list.
    #[serde(default, alias = "Thresholds", skip_serializing_if = "Option::is_none")]
    pub thresholds: Option<Vec<i32>>,
    /// Legacy scalar low threshold (default `20`).
    #[serde(default = "default_threshold", alias = "Threshold")]
    pub threshold: i32,
    /// Per-window state keyed by `"primary"` / `"secondary"`.
    #[serde(default, alias = "Periods")]
    pub periods: BTreeMap<String, QuotaWarningPeriodState>,
}

const fn default_schema() -> i32 {
    1
}

const fn default_threshold() -> i32 {
    20
}

impl Default for QuotaWarningState {
    fn default() -> Self {
        Self::new()
    }
}

impl QuotaWarningState {
    /// Creates an empty schema-1 warning state with default threshold `20`.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            schema: 1,
            epoch: String::new(),
            plan: String::new(),
            thresholds: None,
            threshold: 20,
            periods: BTreeMap::new(),
        }
    }
}

/// Warning event emitted when quota crosses a low threshold or reaches exhaustion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaWarningEvent {
    /// Warning category (`QuotaLow` or `QuotaExhausted`).
    pub category: NotificationCategory,
    /// Window IDs (`["primary"]`, `["secondary"]`, or `["primary", "secondary"]`).
    pub period_ids: Vec<String>,
    /// Threshold value (`1..=99` for `QuotaLow`, active scalar threshold for `QuotaExhausted`).
    pub threshold: i32,
    /// Deterministic incident deduplication identifier.
    pub incident_id: String,
}

/// Pure cross-line detector for quota low and exhaustion warnings.
///
/// Fresh availability can rearm depletion after 15 seconds (and within 120 seconds) without
/// emitting a recovery alert.
#[derive(Debug, Clone)]
pub struct QuotaWarningEngine {
    state: QuotaWarningState,
    previous: BTreeMap<&'static str, f64>,
    available_since: BTreeMap<&'static str, UtcTimestamp>,
    configured_low_thresholds: Option<BTreeSet<i32>>,
    pending_low_baselines: BTreeSet<i32>,
    sequence: i64,
    received_at: Option<UtcTimestamp>,
}

impl Default for QuotaWarningEngine {
    fn default() -> Self {
        Self::new(QuotaWarningState::new())
    }
}

impl QuotaWarningEngine {
    /// Creates a new engine initialized from `state`, resetting to empty if invalid.
    #[must_use]
    pub fn new(state: QuotaWarningState) -> Self {
        let valid_state = if state.schema == 1 && state.periods.len() <= 2 {
            state
        } else {
            QuotaWarningState::new()
        };
        Self {
            state: valid_state,
            previous: BTreeMap::new(),
            available_since: BTreeMap::new(),
            configured_low_thresholds: None,
            pending_low_baselines: BTreeSet::new(),
            sequence: -1,
            received_at: None,
        }
    }

    /// Returns a reference to the persistable [`QuotaWarningState`].
    #[must_use]
    pub const fn state(&self) -> &QuotaWarningState {
        &self.state
    }

    /// Records every policy threshold transition, including remove/re-add between observations.
    ///
    /// Deliberately leaves depletion comparison and recovery timing intact.
    pub fn configure_low_thresholds(&mut self, thresholds: &[i32]) {
        let levels: BTreeSet<i32> = normalize_thresholds(thresholds).into_iter().collect();
        if let Some(prev) = &self.configured_low_thresholds {
            for &lvl in levels.difference(prev) {
                self.pending_low_baselines.insert(lvl);
            }
        }
        self.pending_low_baselines
            .retain(|lvl| levels.contains(lvl));
        self.configured_low_thresholds = Some(levels);
    }

    /// Resets volatile in-memory cross-line baselines.
    pub fn reset_baseline(&mut self) {
        self.previous.clear();
        self.available_since.clear();
        self.sequence = -1;
        self.received_at = None;
    }

    /// Rearms exhaustion alerts for `period_ids` after an explicit confirmed recovery.
    pub fn confirm_recovery(&mut self, period_ids: &[&str]) {
        for &id in period_ids {
            if let Some(period) = self.state.periods.get_mut(id) {
                period.exhaustion_notified = false;
            }
            self.available_since.remove(id);
        }
    }

    /// Observes a quota snapshot using the historical scalar threshold API.
    pub fn observe_scalar(
        &mut self,
        observation: &QuotaObservation,
        threshold: i32,
        now: UtcTimestamp,
    ) -> Vec<QuotaWarningEvent> {
        let effective = if (1..=99).contains(&threshold) {
            threshold
        } else {
            20
        };
        self.observe_inner(observation, &[effective], now, true)
    }

    /// Observes a quota snapshot using dynamic multi-level thresholds (`1..=99`).
    pub fn observe(
        &mut self,
        observation: &QuotaObservation,
        thresholds: &[i32],
        now: UtcTimestamp,
    ) -> Vec<QuotaWarningEvent> {
        self.observe_inner(observation, thresholds, now, false)
    }

    #[allow(clippy::too_many_lines)]
    fn observe_inner(
        &mut self,
        o: &QuotaObservation,
        raw_thresholds: &[i32],
        now: UtcTimestamp,
        scalar: bool,
    ) -> Vec<QuotaWarningEvent> {
        let age = now.seconds_since(o.received_at);
        if o.source != ObservationSource::FullRead || !(-5.0..=120.0).contains(&age) {
            return Vec::new();
        }
        if self.state.epoch != o.epoch {
            self.state = QuotaWarningState::new();
            self.state.epoch.clone_from(&o.epoch);
            self.reset_baseline();
        }
        if o.sequence <= self.sequence
            || self
                .received_at
                .is_some_and(|prev_at| o.received_at < prev_at)
        {
            return Vec::new();
        }
        self.sequence = o.sequence;
        self.received_at = Some(o.received_at);

        let windows: [(&'static str, Option<&QuotaWindowSnapshot>); 2] = [
            ("primary", Some(&o.quota.primary)),
            ("secondary", o.quota.secondary.as_ref()),
        ];

        let plan = o
            .quota
            .plan_type
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let all_windows_valid = windows.iter().filter_map(|(_, w)| *w).all(|w| {
            w.used_percent.is_finite()
                && (0.0..=100.0).contains(&w.used_percent)
                && w.window_duration_mins.unwrap_or(0) > 0
                && w.resets_at.as_secs_f64().is_finite()
        });
        let Some(plan) = plan else {
            self.previous.clear();
            self.available_since.clear();
            return Vec::new();
        };
        if !all_windows_valid {
            self.previous.clear();
            self.available_since.clear();
            return Vec::new();
        }

        if self.state.plan != plan {
            self.state.periods.clear();
            self.previous.clear();
            self.available_since.clear();
            plan.clone_into(&mut self.state.plan);
        }

        let thresholds = normalize_thresholds(raw_thresholds);
        let old_thresholds: Vec<i32> = self
            .state
            .thresholds
            .clone()
            .unwrap_or_else(|| vec![self.state.threshold]);
        let old_set: BTreeSet<i32> = old_thresholds.iter().copied().collect();
        let mut added: BTreeSet<i32> = thresholds
            .iter()
            .copied()
            .filter(|t| !old_set.contains(t))
            .collect();
        for &lvl in &self.pending_low_baselines {
            if thresholds.contains(&lvl) {
                added.insert(lvl);
            }
        }
        self.pending_low_baselines.clear();

        let threshold = thresholds.first().copied().unwrap_or(20);
        let scalar_changed = scalar && self.state.threshold != threshold;
        self.state.thresholds = Some(thresholds.clone());
        self.state.threshold = threshold;

        let mut groups: BTreeMap<NotificationCategory, Vec<String>> = BTreeMap::new();
        let mut identities: BTreeMap<NotificationCategory, Vec<String>> = BTreeMap::new();
        let mut low_crossings: Vec<(String, i32, String)> = Vec::new();

        for (id, window_opt) in windows {
            let Some(window) = window_opt else {
                self.previous.remove(id);
                self.available_since.remove(id);
                continue;
            };
            let remaining = 100.0 - window.used_percent;
            let minutes = window.window_duration_mins.unwrap_or(0);
            let mut period = self
                .state
                .periods
                .get(id)
                .cloned()
                .unwrap_or_else(|| QuotaWarningPeriodState::new(window.resets_at, minutes));

            let drift = window.resets_at.seconds_since(period.reset_anchor);
            if period.window_minutes != minutes || drift >= 60.0 || drift < 0.0 {
                period = QuotaWarningPeriodState::new(window.resets_at, minutes);
                self.previous.remove(id);
                self.available_since.remove(id);
            }

            if period.exhaustion_notified && remaining >= 1.0 {
                if let Some(&since) = self.available_since.get(id) {
                    let elapsed = o.received_at.seconds_since(since);
                    if elapsed > 120.0 {
                        self.available_since.insert(id, o.received_at);
                    } else if elapsed >= 15.0 {
                        period.exhaustion_notified = false;
                        self.available_since.remove(id);
                    }
                } else {
                    self.available_since.insert(id, o.received_at);
                }
            } else {
                self.available_since.remove(id);
            }

            // Missing per-level state is a legacy receipt. Keep its old scalar consumed.
            let mut consumed: BTreeSet<i32> = match &period.consumed_thresholds {
                Some(list) => list.iter().copied().collect(),
                None => {
                    if period.low_notified {
                        let legacy = old_thresholds
                            .first()
                            .copied()
                            .unwrap_or(self.state.threshold);
                        BTreeSet::from([legacy])
                    } else {
                        BTreeSet::new()
                    }
                }
            };
            if scalar_changed && period.low_notified {
                consumed.extend(thresholds.iter().copied());
            }

            let old = self.previous.get(id).copied();
            let mut category: Option<NotificationCategory> = None;
            if let Some(old_remaining) = old {
                for &level in &added {
                    if remaining <= f64::from(level) {
                        consumed.insert(level);
                    }
                }
                let crossed: Vec<i32> = thresholds
                    .iter()
                    .copied()
                    .filter(|&level| {
                        !added.contains(&level)
                            && old_remaining > f64::from(level)
                            && remaining <= f64::from(level)
                            && !consumed.contains(&level)
                    })
                    .collect();
                if old_remaining > 0.0 && remaining <= 0.0 && !period.exhaustion_notified {
                    category = Some(NotificationCategory::QuotaExhausted);
                    period.exhaustion_notified = true;
                    period.incident += 1;
                }
                if remaining > 0.0
                    && !scalar_changed
                    && let Some(&level) = crossed.iter().min()
                {
                    let identity = format!(
                        "{id}:{}:{}",
                        period.reset_anchor.as_secs_f64(),
                        period.incident
                    );
                    low_crossings.push((id.to_owned(), level, identity));
                }
                consumed.extend(crossed);
            } else {
                // Restart/first sample consumes historical crossings without emitting them.
                for &level in &thresholds {
                    if remaining <= f64::from(level) {
                        consumed.insert(level);
                    }
                }
                period.exhaustion_notified = period.exhaustion_notified || remaining <= 0.0;
            }

            period.consumed_thresholds = Some(consumed.iter().copied().rev().collect());
            period.low_notified = period.low_notified || !consumed.is_empty();
            let period_identity = format!(
                "{id}:{}:{}",
                period.reset_anchor.as_secs_f64(),
                period.incident
            );
            self.state.periods.insert(id.to_owned(), period);
            self.previous.insert(id, remaining);

            if let Some(cat) = category {
                groups.entry(cat).or_default().push(id.to_owned());
                identities.entry(cat).or_default().push(period_identity);
            }
        }

        let mut events: Vec<QuotaWarningEvent> = groups
            .into_iter()
            .map(|(cat, period_ids)| {
                let id_joined = identities.get(&cat).map_or_default(|v| v.join("|"));
                QuotaWarningEvent {
                    category: cat,
                    period_ids,
                    threshold,
                    incident_id: format!(
                        "{}:{}:{threshold}:{id_joined}",
                        self.state.epoch,
                        cat.as_str()
                    ),
                }
            })
            .collect();

        if let Some(level) = low_crossings.iter().map(|(_, lvl, _)| *lvl).min() {
            let selected: Vec<&(String, i32, String)> = low_crossings
                .iter()
                .filter(|(_, lvl, _)| *lvl == level)
                .collect();
            let period_ids: Vec<String> = selected.iter().map(|(id, _, _)| id.clone()).collect();
            let id_joined = selected
                .iter()
                .map(|(_, _, ident)| ident.as_str())
                .collect::<Vec<_>>()
                .join("|");
            events.push(QuotaWarningEvent {
                category: NotificationCategory::QuotaLow,
                period_ids,
                threshold: level,
                incident_id: format!(
                    "{}:{}:{level}:{id_joined}",
                    self.state.epoch,
                    NotificationCategory::QuotaLow.as_str()
                ),
            });
        }

        events.sort_by_key(|ev| ev.category.priority());
        events
    }
}

fn normalize_thresholds(values: &[i32]) -> Vec<i32> {
    let unique: BTreeSet<i32> = values
        .iter()
        .copied()
        .filter(|&v| (1..=99).contains(&v))
        .collect();
    unique.into_iter().rev().take(32).collect()
}
