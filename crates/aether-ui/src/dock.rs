//! Dock layout, magnification and hiding rules.
//!
//! The dock is drawn by the glass renderer, but all of its behaviour is geometry and
//! policy: where icons sit, how far a hover magnifies its neighbours, and when the
//! dock should get out of the way. Keeping it here makes the behaviour testable
//! without a GPU.

use aether_core::geom::{Point, Rect};
use aether_core::tokens;

#[derive(Clone, Debug, PartialEq)]
pub struct DockItem {
    pub id: String,
    pub title: String,
    pub running: bool,
    pub pinned: bool,
    pub window_count: u32,
    /// Download/transfer progress for the icon ring, 0..=1.
    pub progress: Option<f32>,
    pub badge: Option<u32>,
}

impl DockItem {
    pub fn app(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            running: false,
            pinned: true,
            window_count: 0,
            progress: None,
            badge: None,
        }
    }

    /// Running-but-not-pinned apps appear after pinned ones, as in a real dock.
    pub fn is_transient(&self) -> bool {
        !self.pinned && self.running
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DockLayout {
    pub icons: Vec<(String, Rect)>,
    pub bounds: Rect,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DockEdge {
    Bottom,
    Top,
    Left,
    Right,
}

impl DockEdge {
    pub fn is_horizontal(self) -> bool {
        matches!(self, DockEdge::Bottom | DockEdge::Top)
    }
}

/// Gaussian magnification: 1.0 at rest, `max_scale` directly under the cursor,
/// falling off with distance. Bounded so a neighbour can never invert layout order.
pub fn magnified_scale(index: usize, hover: Option<usize>, max_scale: f32) -> f32 {
    let max_scale = max_scale.clamp(1.0, 1.8);
    match hover {
        None => 1.0,
        Some(h) => {
            if index == h {
                max_scale
            } else {
                let d = index.abs_diff(h) as f32;
                let s = 1.0 + (max_scale - 1.0) * (-(d * d) / 2.2).exp();
                s.clamp(1.0, max_scale)
            }
        }
    }
}

/// Lay out icons centred within `area`, honouring magnification and edge.
pub fn layout(
    items: &[DockItem],
    area: Rect,
    icon_size: f32,
    spacing: f32,
    hover: Option<usize>,
    max_scale: f32,
    edge: DockEdge,
) -> DockLayout {
    let n = items.len();
    if n == 0 {
        return DockLayout {
            icons: Vec::new(),
            bounds: Rect::new(area.x, area.y, 0.0, 0.0),
        };
    }
    let scales: Vec<f32> = (0..n)
        .map(|i| magnified_scale(i, hover, max_scale))
        .collect();
    let total: f32 =
        scales.iter().map(|s| icon_size * s).sum::<f32>() + spacing * (n.saturating_sub(1)) as f32;
    let mut cursor = match edge {
        DockEdge::Bottom | DockEdge::Top => area.x + (area.w - total) * 0.5,
        DockEdge::Left | DockEdge::Right => area.x,
    };
    let mut icons = Vec::with_capacity(n);
    for (i, item) in items.iter().enumerate() {
        let size = icon_size * scales[i];
        let rect = match edge {
            DockEdge::Bottom => Rect::new(cursor, area.bottom() - size, size, size),
            DockEdge::Top => Rect::new(cursor, area.y, size, size),
            DockEdge::Left | DockEdge::Right => {
                Rect::new(area.x + (area.w - size) * 0.5, cursor, size, size)
            }
        };
        icons.push((item.id.clone(), rect));
        cursor += size
            + if DockEdge::Bottom == edge || DockEdge::Top == edge {
                spacing
            } else {
                0.0
            };
        if !edge.is_horizontal() {
            cursor += spacing;
        }
    }
    let bounds = if edge.is_horizontal() {
        Rect::new(
            area.x + (area.w - total) * 0.5,
            area.bottom() - icon_size * max_scale,
            total,
            icon_size * max_scale,
        )
    } else {
        Rect::new(area.x, area.y, icon_size * max_scale, total)
    };
    DockLayout { icons, bounds }
}

/// Which dock item is under the cursor.
pub fn hit(layout: &DockLayout, p: Point) -> Option<&str> {
    layout
        .icons
        .iter()
        .find(|(_, r)| r.inset(-4.0).contains(p))
        .map(|(id, _)| id.as_str())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HideReason {
    FullscreenApplication,
    GamingMode,
    OverlappingWindow,
    UserRequest,
}

#[derive(Clone, Debug)]
pub struct HideRules {
    pub auto_hide: bool,
    pub hide_on_fullscreen: bool,
    pub hide_on_overlap: bool,
    /// Fraction of the dock a window must cover before the dock hides.
    pub overlap_threshold: f32,
}

impl Default for HideRules {
    fn default() -> Self {
        Self {
            auto_hide: true,
            hide_on_fullscreen: true,
            hide_on_overlap: true,
            overlap_threshold: 0.85,
        }
    }
}

/// Decide whether the dock should be visible right now.
pub fn hide_decision(
    rules: &HideRules,
    fullscreen_app: bool,
    gaming: bool,
    foreground: Option<Rect>,
    dock_rect: Rect,
) -> Option<HideReason> {
    if !rules.auto_hide {
        return None;
    }
    if fullscreen_app && rules.hide_on_fullscreen {
        return Some(HideReason::FullscreenApplication);
    }
    if gaming {
        return Some(HideReason::GamingMode);
    }
    if rules.hide_on_overlap {
        if let Some(win) = foreground {
            if dock_rect.overlap_ratio(win) >= rules.overlap_threshold {
                return Some(HideReason::OverlappingWindow);
            }
        }
    }
    None
}

/// Move an item within the dock. Out-of-range moves are no-ops.
pub fn reorder(items: &[DockItem], from: usize, to: usize) -> Vec<DockItem> {
    let mut out = items.to_vec();
    if from >= out.len() || to >= out.len() || from == to {
        return out;
    }
    let item = out.remove(from);
    out.insert(to, item);
    out
}

/// Group taskbar windows by application id, preserving first-seen order.
pub fn group_windows(windows: &[(u32, String)]) -> Vec<(String, Vec<u32>)> {
    let mut groups: Vec<(String, Vec<u32>)> = Vec::new();
    for (hwnd, app) in windows {
        match groups.iter_mut().find(|(a, _)| a == app) {
            Some((_, ids)) => ids.push(*hwnd),
            None => groups.push((app.clone(), vec![*hwnd])),
        }
    }
    groups
}

/// Dock height for a monitor, in DIPs, used for AppBar reservation (only when the
/// user explicitly replaces the Windows taskbar).
pub fn reserved_height(icon_size: f32, padding: f32) -> f32 {
    icon_size.clamp(24.0, 96.0) + padding.max(0.0) * 2.0 + tokens::DOCK_HEIGHT * 0.05
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(n: usize) -> Vec<DockItem> {
        (0..n)
            .map(|i| DockItem::app(format!("app{i}"), format!("App {i}")))
            .collect()
    }

    #[test]
    fn icons_are_centred_and_do_not_overlap() {
        let area = Rect::new(0.0, 1000.0, 1920.0, 80.0);
        let layout = layout(&items(10), area, 44.0, 10.0, None, 1.5, DockEdge::Bottom);
        assert_eq!(layout.icons.len(), 10);
        for pair in layout.icons.windows(2) {
            assert!(pair[0].1.right() <= pair[1].1.x + 0.01, "icons overlap");
        }
        let first = layout.icons[0].1;
        let last = layout.icons[9].1;
        let left_gap = first.x;
        let right_gap = area.right() - last.right();
        assert!((left_gap - right_gap).abs() < 0.5, "not centred");
    }

    #[test]
    fn magnification_peaks_at_cursor_and_is_monotonic() {
        assert_eq!(magnified_scale(0, None, 1.5), 1.0);
        assert_eq!(magnified_scale(5, Some(5), 1.6), 1.6);
        let near = magnified_scale(6, Some(5), 1.6);
        let far = magnified_scale(9, Some(5), 1.6);
        assert!(near > far && far >= 1.0);
        // Out-of-range requests are clamped rather than trusted.
        assert_eq!(magnified_scale(0, Some(0), 9.0), 1.8);
    }

    #[test]
    fn magnification_changes_size_but_keeps_order() {
        let area = Rect::new(0.0, 1000.0, 1920.0, 80.0);
        let layout = layout(&items(8), area, 44.0, 8.0, Some(4), 1.6, DockEdge::Bottom);
        for pair in layout.icons.windows(2) {
            assert!(pair[0].1.x < pair[1].1.x, "order must be stable");
        }
        assert!(layout.icons[4].1.w > layout.icons[0].1.w);
    }

    #[test]
    fn vertical_dock_layout_works() {
        let area = Rect::new(0.0, 0.0, 80.0, 1080.0);
        let layout = layout(&items(5), area, 44.0, 8.0, None, 1.4, DockEdge::Left);
        assert_eq!(layout.icons.len(), 5);
        for pair in layout.icons.windows(2) {
            assert!(pair[0].1.bottom() <= pair[1].1.y + 0.01);
        }
    }

    #[test]
    fn hit_testing_finds_the_icon_under_the_cursor() {
        let area = Rect::new(0.0, 1000.0, 1920.0, 80.0);
        let layout = layout(&items(3), area, 44.0, 10.0, None, 1.5, DockEdge::Bottom);
        let (id, rect) = &layout.icons[1];
        assert_eq!(hit(&layout, rect.center()), Some(id.as_str()));
        assert_eq!(hit(&layout, Point::new(5.0, 5.0)), None);
    }

    #[test]
    fn hiding_rules_cover_fullscreen_gaming_and_overlap() {
        let dock = Rect::new(700.0, 1020.0, 520.0, 60.0);
        let rules = HideRules::default();
        assert_eq!(
            hide_decision(&rules, true, false, None, dock),
            Some(HideReason::FullscreenApplication)
        );
        assert_eq!(
            hide_decision(&rules, false, true, None, dock),
            Some(HideReason::GamingMode)
        );
        let covering = Rect::new(0.0, 0.0, 1920.0, 1080.0);
        assert_eq!(
            hide_decision(&rules, false, false, Some(covering), dock),
            Some(HideReason::OverlappingWindow)
        );
        let small = Rect::new(0.0, 0.0, 400.0, 300.0);
        assert_eq!(hide_decision(&rules, false, false, Some(small), dock), None);
        let manual = HideRules {
            auto_hide: false,
            ..Default::default()
        };
        assert_eq!(
            hide_decision(&manual, true, true, Some(covering), dock),
            None
        );
    }

    #[test]
    fn reorder_moves_and_rejects_bad_indices() {
        let list = items(4);
        let moved = reorder(&list, 0, 3);
        let ids: Vec<_> = moved.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, vec!["app1", "app2", "app3", "app0"]);
        assert_eq!(reorder(&list, 9, 0).len(), 4);
        assert_eq!(reorder(&list, 1, 1)[1].id, "app1");
    }

    #[test]
    fn windows_group_by_application_in_order() {
        let windows = vec![
            (1u32, "code".to_string()),
            (2, "firefox".to_string()),
            (3, "code".to_string()),
        ];
        let groups = group_windows(&windows);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0], ("code".to_string(), vec![1, 3]));
        assert_eq!(groups[1].1, vec![2]);
    }

    #[test]
    fn reserved_height_is_bounded() {
        assert!(reserved_height(44.0, 8.0) > 44.0);
        assert!(reserved_height(500.0, -5.0) <= 96.0 + 3.0);
    }
}
