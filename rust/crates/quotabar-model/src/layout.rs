//! Platform-independent geometric primitives and popover/bubble layout calculators.

use serde::{Deserialize, Serialize};

/// 2D point in floating-point logical coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Point {
    /// Horizontal coordinate.
    pub x: f64,
    /// Vertical coordinate.
    pub y: f64,
}

impl Point {
    /// Origin `(0.0, 0.0)`.
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    /// Creates a new point.
    #[must_use]
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

/// 2D size in floating-point logical units.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Size {
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
}

impl Size {
    /// Zero size `(0.0, 0.0)`.
    pub const ZERO: Self = Self {
        width: 0.0,
        height: 0.0,
    };

    /// Creates a new size.
    #[must_use]
    pub const fn new(width: f64, height: f64) -> Self {
        Self { width, height }
    }
}

/// Axis-aligned rectangle in floating-point logical coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rect {
    /// Origin X.
    pub x: f64,
    /// Origin Y.
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
}

impl Rect {
    /// Zero rectangle at `(0, 0)` with size `(0, 0)`.
    pub const ZERO: Self = Self {
        x: 0.0,
        y: 0.0,
        width: 0.0,
        height: 0.0,
    };

    /// Creates a rectangle from coordinates and dimensions.
    #[must_use]
    pub const fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Creates a rectangle from origin point and size.
    #[must_use]
    pub const fn from_origin_size(origin: Point, size: Size) -> Self {
        Self {
            x: origin.x,
            y: origin.y,
            width: size.width,
            height: size.height,
        }
    }

    /// Minimum X coordinate (`x`).
    #[must_use]
    pub const fn min_x(self) -> f64 {
        self.x
    }

    /// Maximum X coordinate (`x + width`).
    #[must_use]
    pub fn max_x(self) -> f64 {
        self.x + self.width
    }

    /// Minimum Y coordinate (`y`).
    #[must_use]
    pub const fn min_y(self) -> f64 {
        self.y
    }

    /// Midpoint Y coordinate (`y + height / 2`).
    #[must_use]
    pub fn mid_y(self) -> f64 {
        self.y + self.height * 0.5
    }

    /// Maximum Y coordinate (`y + height`).
    #[must_use]
    pub fn max_y(self) -> f64 {
        self.y + self.height
    }

    /// Returns a rectangle inset by `(dx, dy)` on all sides.
    #[must_use]
    pub fn inset_by(self, dx: f64, dy: f64) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
            width: self.width - dx * 2.0,
            height: self.height - dy * 2.0,
        }
    }
}

/// Monitor work area bounds with clamping and squared-distance helpers (used for floating badge
/// multi-monitor recovery).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct WorkArea {
    /// Origin X.
    pub x: f64,
    /// Origin Y.
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
}

impl WorkArea {
    /// Creates a work area.
    #[must_use]
    pub const fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Clamps a rectangle of size `(width, height)` so it stays inside this work area.
    #[must_use]
    pub fn clamp(self, x: f64, y: f64, width: f64, height: f64) -> Point {
        let max_x = self.x + (self.width - width).max(0.0);
        let max_y = self.y + (self.height - height).max(0.0);
        Point::new(x.clamp(self.x, max_x), y.clamp(self.y, max_y))
    }

    /// Returns the squared Euclidean distance from `(x, y)` to this work area (`0` when inside).
    #[must_use]
    pub fn distance_squared(self, x: f64, y: f64) -> f64 {
        let dx = (self.x - x).max(0.0).max(x - self.x - self.width);
        let dy = (self.y - y).max(0.0).max(y - self.y - self.height);
        dx * dx + dy * dy
    }
}

/// Places an attached panel below or above `indicator_frame` within `visible_frame`
/// (`AppKit` bottom-left Y-up coordinate system).
pub struct AttachedPanelLayout;

impl AttachedPanelLayout {
    /// Computes the panel frame attached to `indicator_frame`.
    #[must_use]
    pub fn frame(
        indicator_frame: Rect,
        panel_size: Size,
        visible_frame: Rect,
        screen_margin: f64,
        control_gap: f64,
    ) -> Rect {
        let width = panel_size
            .width
            .max(0.0)
            .min((visible_frame.width - screen_margin * 2.0).max(0.0));
        let maximum_panel_height = (visible_frame.height - screen_margin * 2.0).max(0.0);
        let desired_height = panel_size.height.max(0.0).min(maximum_panel_height);
        let minimum_x = visible_frame.min_x() + screen_margin;
        let maximum_x = visible_frame.max_x() - width - screen_margin;
        let leading_x = indicator_frame.min_x();
        let trailing_x = indicator_frame.max_x() - width;

        let x = if leading_x >= minimum_x && leading_x <= maximum_x {
            leading_x
        } else if trailing_x >= minimum_x && trailing_x <= maximum_x {
            trailing_x
        } else {
            leading_x.max(minimum_x).min(maximum_x)
        };

        let minimum_y = visible_frame.min_y() + screen_margin;
        let maximum_y = visible_frame.max_y() - screen_margin;
        let below_available = (indicator_frame.min_y() - control_gap - minimum_y).max(0.0);
        let above_available = (maximum_y - indicator_frame.max_y() - control_gap).max(0.0);
        let place_below = below_available >= desired_height || above_available == 0.0;
        let side_available_height = if place_below {
            below_available
        } else {
            above_available
        };
        let height = desired_height.min(side_available_height);
        let y = if place_below {
            indicator_frame.min_y() - control_gap - height
        } else {
            indicator_frame.max_y() + control_gap
        };
        Rect::new(x, y, width, height)
    }
}

/// Top-left normalized notification bubble placement calculator.
pub struct NotificationBubbleLayout;

impl NotificationBubbleLayout {
    /// Places a notification bubble of `size` above or below `anchor` inside `work_area`
    /// (top-left origin), returning `None` if it cannot fit.
    #[must_use]
    pub fn place(anchor: Rect, work_area: Rect, size: Size) -> Option<Rect> {
        let inset = work_area.inset_by(8.0, 8.0);
        if size.width <= 0.0
            || size.height <= 0.0
            || size.width > inset.width
            || size.height > inset.height
        {
            return None;
        }
        let x = anchor
            .min_x()
            .max(inset.min_x())
            .min(inset.max_x() - size.width);
        let above = anchor.min_y() - 8.0 - size.height;
        let below = anchor.max_y() + 8.0;
        if above >= inset.min_y() {
            return Some(Rect::from_origin_size(Point::new(x, above), size));
        }
        if below + size.height <= inset.max_y() {
            return Some(Rect::from_origin_size(Point::new(x, below), size));
        }
        None
    }
}

/// Sub-frames inside the detail card header.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaDetailHeaderFrames {
    /// Card title frame.
    pub title: Rect,
    /// Optional lock button frame (`Rect::ZERO` when hidden).
    pub lock_button: Rect,
    /// Version badge frame.
    pub version_badge: Rect,
    /// Primary quota label frame.
    pub primary_label: Rect,
    /// Primary remaining percentage frame.
    pub remaining: Rect,
    /// Primary progress bar frame.
    pub progress: Rect,
    /// Secondary quota label frame (`Rect::ZERO` when hidden).
    pub secondary_label: Rect,
    /// Secondary remaining percentage frame (`Rect::ZERO` when hidden).
    pub secondary_remaining: Rect,
    /// Secondary progress bar frame (`Rect::ZERO` when hidden).
    pub secondary_progress: Rect,
}

/// Sub-frames for the body sections of the detail card.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QuotaDetailInformationFrames {
    /// Top divider below header.
    pub top_divider: Rect,
    /// Token usage chart band (`Rect::ZERO` when hidden).
    pub token_band: Rect,
    /// Divider below token usage band (`Rect::ZERO` when hidden).
    pub token_divider: Rect,
    /// Scrollable detail rows area.
    pub row_area: Rect,
    /// Divider above footer.
    pub footer_divider: Rect,
    /// Account footer area.
    pub footer: Rect,
}

/// Geometric layout engine for the quota detail card popover.
pub struct QuotaDetailLayout;

impl QuotaDetailLayout {
    /// Default popover width.
    pub const WIDTH: f64 = 360.0;
    /// Single-window header height.
    pub const HEADER_HEIGHT: f64 = 120.0;
    /// Dual-window header height.
    pub const DUAL_QUOTA_HEADER_HEIGHT: f64 = 171.0;
    /// Standard detail row height.
    pub const ROW_HEIGHT: f64 = 32.0;
    /// Vertical padding.
    pub const VERTICAL_PADDING: f64 = 16.0;
    /// Minimum margin from visible screen edges.
    pub const SCREEN_MARGIN: f64 = 8.0;
    /// Gap between anchor control and detail card.
    pub const CONTROL_GAP: f64 = 8.0;
    /// Token usage chart band height.
    pub const TOKEN_BAND_HEIGHT: f64 = 150.0;
    /// Gap above and below token usage chart band.
    pub const TOKEN_BAND_GAP: f64 = 6.0;
    /// Total height reserved for token usage band including gaps.
    pub const TOKEN_BAND_RESERVED_HEIGHT: f64 =
        Self::TOKEN_BAND_HEIGHT + Self::TOKEN_BAND_GAP * 2.0;
    /// Horizontal content inset.
    pub const CONTENT_HORIZONTAL_INSET: f64 = 18.0;
    /// Top gap above detail row viewport.
    pub const ROW_TOP_GAP: f64 = 10.0;
    /// Footer bar height.
    pub const FOOTER_HEIGHT: f64 = 44.0;
    /// Minimum resizable row viewport height (2 rows).
    pub const MINIMUM_ROW_VIEWPORT_HEIGHT: f64 = Self::ROW_HEIGHT * 2.0;
    /// Default row viewport height (8 rows).
    pub const DEFAULT_ROW_VIEWPORT_HEIGHT: f64 = Self::ROW_HEIGHT * 8.0;

    /// Returns the header height based on whether a secondary quota window is visible.
    #[must_use]
    pub const fn header_height(secondary_quota_visible: bool) -> f64 {
        if secondary_quota_visible {
            Self::DUAL_QUOTA_HEADER_HEIGHT
        } else {
            Self::HEADER_HEIGHT
        }
    }

    /// Computes ceiling width for the detail title.
    #[must_use]
    pub fn title_width(intrinsic_width: f64, fitting_width: f64) -> f64 {
        intrinsic_width.max(fitting_width).max(0.0).ceil()
    }

    /// Computes header sub-frames within `bounds`.
    #[must_use]
    pub fn header_frames(
        bounds: Rect,
        title_width: f64,
        version_badge_width: f64,
        lock_button_width: f64,
        secondary_quota_visible: bool,
    ) -> QuotaDetailHeaderFrames {
        let badge_width = version_badge_width.max(0.0);
        let resolved_lock_width = lock_button_width.max(0.0);
        let title_x = bounds.min_x() + Self::CONTENT_HORIZONTAL_INSET + 32.0 + 10.0;
        let version_badge = Rect::new(
            bounds.max_x() - Self::CONTENT_HORIZONTAL_INSET - badge_width,
            bounds.max_y() - 42.0,
            badge_width,
            22.0,
        );
        let lock_button = if resolved_lock_width > 0.0 {
            Rect::new(
                version_badge.min_x() - 6.0 - resolved_lock_width,
                version_badge.mid_y() - 13.0,
                resolved_lock_width,
                26.0,
            )
        } else {
            Rect::ZERO
        };
        let trailing_min_x = if resolved_lock_width > 0.0 {
            lock_button.min_x()
        } else {
            version_badge.min_x()
        };
        let maximum_title_width = (trailing_min_x - 8.0 - title_x).max(0.0);
        let title = Rect::new(
            title_x,
            bounds.max_y() - 42.0,
            title_width.max(0.0).min(maximum_title_width),
            22.0,
        );
        let quota_width = (bounds.width - Self::CONTENT_HORIZONTAL_INSET * 2.0).max(0.0);
        let quota_label_width = (quota_width * 0.5).floor();
        let quota_value_x = bounds.min_x() + Self::CONTENT_HORIZONTAL_INSET + quota_label_width;
        let quota_value_width = (quota_width - quota_label_width).max(0.0);
        let primary_label = Rect::new(
            bounds.min_x() + Self::CONTENT_HORIZONTAL_INSET,
            bounds.max_y() - 82.0,
            quota_label_width,
            20.0,
        );
        let remaining = Rect::new(
            quota_value_x,
            bounds.max_y() - 86.0,
            quota_value_width,
            28.0,
        );
        let progress = Rect::new(
            bounds.min_x() + Self::CONTENT_HORIZONTAL_INSET,
            bounds.max_y() - 99.0,
            quota_width,
            6.0,
        );
        let (secondary_label, secondary_remaining, secondary_progress) = if secondary_quota_visible
        {
            (
                Rect::new(
                    bounds.min_x() + Self::CONTENT_HORIZONTAL_INSET,
                    bounds.max_y() - 129.0,
                    quota_label_width,
                    20.0,
                ),
                Rect::new(
                    quota_value_x,
                    bounds.max_y() - 133.0,
                    quota_value_width,
                    28.0,
                ),
                Rect::new(
                    bounds.min_x() + Self::CONTENT_HORIZONTAL_INSET,
                    bounds.max_y() - 146.0,
                    quota_width,
                    6.0,
                ),
            )
        } else {
            (Rect::ZERO, Rect::ZERO, Rect::ZERO)
        };

        QuotaDetailHeaderFrames {
            title,
            lock_button,
            version_badge,
            primary_label,
            remaining,
            progress,
            secondary_label,
            secondary_remaining,
            secondary_progress,
        }
    }

    /// Computes body information frames within `bounds`.
    #[must_use]
    pub fn information_frames(
        bounds: Rect,
        token_usage_visible: bool,
        secondary_quota_visible: bool,
    ) -> QuotaDetailInformationFrames {
        let hdr_height = Self::header_height(secondary_quota_visible);
        let token_band = if token_usage_visible {
            Rect::new(
                bounds.min_x() + Self::CONTENT_HORIZONTAL_INSET,
                bounds.max_y() - hdr_height - Self::TOKEN_BAND_GAP - Self::TOKEN_BAND_HEIGHT,
                (bounds.width - Self::CONTENT_HORIZONTAL_INSET * 2.0).max(0.0),
                Self::TOKEN_BAND_HEIGHT,
            )
        } else {
            Rect::ZERO
        };
        let footer = Self::footer_frame(bounds);
        QuotaDetailInformationFrames {
            top_divider: Rect::new(
                bounds.min_x(),
                bounds.max_y() - hdr_height,
                bounds.width,
                1.0,
            ),
            token_band,
            token_divider: if token_usage_visible {
                Rect::new(
                    bounds.min_x() + Self::CONTENT_HORIZONTAL_INSET,
                    token_band.min_y() - Self::TOKEN_BAND_GAP * 0.5,
                    (bounds.width - Self::CONTENT_HORIZONTAL_INSET * 2.0).max(0.0),
                    1.0,
                )
            } else {
                Rect::ZERO
            },
            row_area: Self::row_area_frame(bounds, token_usage_visible, secondary_quota_visible),
            footer_divider: Rect::new(bounds.min_x(), footer.max_y(), bounds.width, 1.0),
            footer,
        }
    }

    /// Computes the scrollable detail row area frame.
    #[must_use]
    pub fn row_area_frame(
        bounds: Rect,
        token_usage_visible: bool,
        secondary_quota_visible: bool,
    ) -> Rect {
        let info_height = Self::header_height(secondary_quota_visible);
        let reserved = info_height
            + if token_usage_visible {
                Self::TOKEN_BAND_RESERVED_HEIGHT
            } else {
                0.0
            }
            + Self::FOOTER_HEIGHT;
        Rect::new(
            bounds.min_x(),
            bounds.min_y() + Self::FOOTER_HEIGHT + Self::ROW_TOP_GAP,
            bounds.width,
            (bounds.height - Self::ROW_TOP_GAP - reserved).max(0.0),
        )
    }

    /// Computes the footer bar frame.
    #[must_use]
    pub const fn footer_frame(bounds: Rect) -> Rect {
        Rect::new(
            bounds.min_x(),
            bounds.min_y(),
            bounds.width,
            Self::FOOTER_HEIGHT,
        )
    }

    /// Computes the minimum resizable popover height.
    #[must_use]
    pub fn minimum_resizable_height(
        token_usage_visible: bool,
        secondary_quota_visible: bool,
    ) -> f64 {
        Self::header_height(secondary_quota_visible)
            + if token_usage_visible {
                Self::TOKEN_BAND_RESERVED_HEIGHT
            } else {
                0.0
            }
            + Self::FOOTER_HEIGHT
            + Self::ROW_TOP_GAP
            + Self::MINIMUM_ROW_VIEWPORT_HEIGHT
    }

    /// Computes natural content height for `row_count` standard rows.
    #[must_use]
    #[allow(clippy::cast_precision_loss)]
    pub fn content_height_for_rows(
        row_count: usize,
        token_usage_visible: bool,
        secondary_quota_visible: bool,
    ) -> f64 {
        Self::content_height(
            (row_count as f64) * Self::ROW_HEIGHT,
            token_usage_visible,
            secondary_quota_visible,
        )
    }

    /// Computes natural content height for a given `row_content_height`.
    #[must_use]
    pub fn content_height(
        row_content_height: f64,
        token_usage_visible: bool,
        secondary_quota_visible: bool,
    ) -> f64 {
        Self::header_height(secondary_quota_visible)
            + Self::ROW_TOP_GAP
            + Self::DEFAULT_ROW_VIEWPORT_HEIGHT.max(row_content_height.max(0.0))
            + if token_usage_visible {
                Self::TOKEN_BAND_RESERVED_HEIGHT
            } else {
                0.0
            }
            + Self::FOOTER_HEIGHT
    }

    /// Computes the complete detail popover frame positioned relative to `indicator_frame`.
    #[must_use]
    pub fn frame(
        indicator_frame: Rect,
        row_content_height: f64,
        visible_frame: Rect,
        token_usage_visible: bool,
        secondary_quota_visible: bool,
        requested_height: Option<f64>,
    ) -> Rect {
        let available_height = (visible_frame.height - Self::SCREEN_MARGIN * 2.0).max(0.0);
        let natural_height = Self::content_height(
            row_content_height,
            token_usage_visible,
            secondary_quota_visible,
        );
        let minimum_height = available_height.min(Self::minimum_resizable_height(
            token_usage_visible,
            secondary_quota_visible,
        ));
        let desired_height = requested_height
            .unwrap_or(natural_height)
            .max(minimum_height)
            .min(available_height);
        let card_width =
            Self::WIDTH.min((visible_frame.width - Self::SCREEN_MARGIN * 2.0).max(0.0));
        AttachedPanelLayout::frame(
            indicator_frame,
            Size::new(card_width, desired_height),
            visible_frame,
            Self::SCREEN_MARGIN,
            Self::CONTROL_GAP,
        )
    }

    /// Computes the invisible hover bridge rectangle between `indicator_frame` and `detail_frame`,
    /// or `None` when they do not overlap horizontally or are already touching/overlapping vertically.
    #[must_use]
    pub fn hover_bridge_frame(indicator_frame: Rect, detail_frame: Rect) -> Option<Rect> {
        let min_x = indicator_frame.min_x().max(detail_frame.min_x());
        let max_x = indicator_frame.max_x().min(detail_frame.max_x());
        if max_x <= min_x {
            return None;
        }
        if detail_frame.min_y() >= indicator_frame.max_y() {
            return Some(Rect::new(
                min_x,
                indicator_frame.max_y(),
                max_x - min_x,
                detail_frame.min_y() - indicator_frame.max_y(),
            ));
        }
        if indicator_frame.min_y() >= detail_frame.max_y() {
            return Some(Rect::new(
                min_x,
                detail_frame.max_y(),
                max_x - min_x,
                indicator_frame.min_y() - detail_frame.max_y(),
            ));
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::{NotificationBubbleLayout, QuotaDetailLayout, Rect, Size, WorkArea};

    #[test]
    fn notification_bubble_layout_clamps_to_negative_monitor_and_rejects_tiny_area() {
        let work = Rect::new(-800.0, 0.0, 800.0, 600.0);
        let placed = NotificationBubbleLayout::place(
            Rect::new(-100.0, 550.0, 90.0, 30.0),
            work,
            Size::new(368.0, 150.0),
        );
        assert!(placed.is_some());
        if let Some(rect) = placed {
            assert!(rect.min_x() >= work.min_x() + 8.0);
            assert!(rect.max_x() <= work.max_x() - 8.0);
            assert!((rect.max_y() - 542.0).abs() < f64::EPSILON);
        }
        assert_eq!(
            NotificationBubbleLayout::place(
                Rect::ZERO,
                Rect::new(0.0, 0.0, 200.0, 100.0),
                Size::new(368.0, 150.0)
            ),
            None
        );
    }

    #[test]
    fn detail_layout_and_work_area_clamp_behave_consistently() {
        let visible = Rect::new(0.0, 0.0, 1440.0, 900.0);
        let indicator = Rect::new(1100.0, 870.0, 120.0, 24.0);
        let frame = QuotaDetailLayout::frame(indicator, 256.0, visible, true, true, None);
        assert!(frame.max_x() <= visible.max_x() - QuotaDetailLayout::SCREEN_MARGIN);
        assert!(frame.max_y() <= indicator.min_y() - QuotaDetailLayout::CONTROL_GAP + 0.01);

        let bridge = QuotaDetailLayout::hover_bridge_frame(indicator, frame);
        assert!(bridge.is_some());

        let wa = WorkArea::new(0.0, 0.0, 1920.0, 1080.0);
        let clamped = wa.clamp(2000.0, -50.0, 100.0, 30.0);
        assert!((clamped.x - 1820.0).abs() < f64::EPSILON);
        assert!((clamped.y - 0.0).abs() < f64::EPSILON);
        assert!((wa.distance_squared(500.0, 500.0) - 0.0).abs() < f64::EPSILON);
    }
}
