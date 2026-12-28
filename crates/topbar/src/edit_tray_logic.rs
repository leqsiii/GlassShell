//! Pure layout, drag-and-drop, and spring animation logic for TopBar Edit Mode
//! and the expandable System Tray.
//!
//! Kept free of Win32 HWND handles so every invariant is deterministically unit-tested.

use glass_core::{Spring, TopBarModuleId, TopBarZone};
use glass_gfx::MotionTokens;
use std::collections::HashMap;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

/// Minimum pointer travel in DIPs before a press on a System Tray icon transitions
/// from a native click into a drag-to-hide / drag-to-promote gesture.
pub const TRAY_DRAG_THRESHOLD_DIP: f32 = 5.5;

/// Minimum pointer travel in DIPs before a press on a TopBar Edit Mode capsule
/// transitions from a visibility-toggle click into a drag gesture.
pub const EDIT_DRAG_THRESHOLD_DIP: f32 = 4.5;

/// Frame-by-frame visual state of the expanding System Tray container.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrayExpandFrame {
    /// Clamped animation progress in `0.0..=1.0`.
    pub progress: f32,
    /// Animated container width in DIPs (`0.0..=full_width_dip`).
    pub visible_width_dip: f32,
    /// Opacity for `OpacityLayerGuard` (`0.0..=1.0`), ramping cleanly after space opens.
    pub opacity: f32,
    /// Subtle horizontal slide offset in DIPs as icons glide out from behind the arrow.
    pub slide_offset_dip: f32,
    /// Chevron rotation angle in degrees (`0.0` collapsed → `180.0` expanded).
    pub arrow_rotation_deg: f32,
}

/// Computes the visual metrics of the expanding tray container for a given `progress`.
pub fn compute_tray_expand_layout(full_width_dip: f32, progress: f32) -> TrayExpandFrame {
    let p = progress.clamp(0.0, 1.0);
    let full = full_width_dip.max(0.0);
    let visible_width_dip = full * p;
    let opacity = ((p - 0.08) / 0.82).clamp(0.0, 1.0);
    let slide_offset_dip = (1.0 - p) * 8.0;
    let arrow_rotation_deg = p * 180.0;
    TrayExpandFrame {
        progress: p,
        visible_width_dip,
        opacity,
        slide_offset_dip,
        arrow_rotation_deg,
    }
}

/// Advances the tray expand/collapse spring by `dt` seconds.
/// Respects Reduced Motion (`!motion.enabled`) by snapping immediately in 0 extra frames.
/// Returns `true` if the spring is still animating (zero-idle settles to `false`).
pub fn step_tray_expand_spring(
    spring: &mut Spring,
    expanded: bool,
    dt: f32,
    motion: &MotionTokens,
) -> bool {
    let target = if expanded { 1.0 } else { 0.0 };
    spring.config = motion.paced(glass_core::SpringConfig::TRAY_EXPAND);
    spring.set_target(target);
    motion.step_spring(spring, dt)
}

/// Rotates a 2D point `(px, py)` around origin `(cx, cy)` by `angle_deg` degrees clockwise.
pub fn rotate_point_deg(px: f32, py: f32, cx: f32, cy: f32, angle_deg: f32) -> (f32, f32) {
    let rad = angle_deg.to_radians();
    let (sin_a, cos_a) = rad.sin_cos();
    let dx = px - cx;
    let dy = py - cy;
    (cx + dx * cos_a - dy * sin_a, cy + dx * sin_a + dy * cos_a)
}

/// Returns `true` once pointer movement exceeds [`TRAY_DRAG_THRESHOLD_DIP`].
pub fn exceeds_tray_drag_threshold(dx_dip: f32, dy_dip: f32) -> bool {
    (dx_dip * dx_dip + dy_dip * dy_dip) >= TRAY_DRAG_THRESHOLD_DIP * TRAY_DRAG_THRESHOLD_DIP
}

/// Returns `true` once pointer movement exceeds [`EDIT_DRAG_THRESHOLD_DIP`].
pub fn exceeds_edit_drag_threshold(dx_dip: f32, dy_dip: f32) -> bool {
    (dx_dip * dx_dip + dy_dip * dy_dip) >= EDIT_DRAG_THRESHOLD_DIP * EDIT_DRAG_THRESHOLD_DIP
}

/// Classifies whether a dragged tray icon dropped at `(drop_x_dip, drop_y_dip)` should be
/// **Always Visible in TopBar** (`true`) or **Hidden under Arrow** (`false`).
///
/// - Dragging significantly below the TopBar (`drop_y_dip > bar_height_dip + 14.0`) always
///   hides the icon under the arrow (matching Windows 11 muscle memory).
/// - Otherwise, the arrow acts as a divider: in LTR, right of the arrow is Always Visible
///   and left of the arrow is Hidden under Arrow (mirrored in RTL).
pub fn classify_tray_drop_promoted(
    drop_x_dip: f32,
    drop_y_dip: f32,
    bar_height_dip: f32,
    arrow_center_x_dip: f32,
    rtl: bool,
) -> bool {
    if drop_y_dip > bar_height_dip + 14.0 {
        return false;
    }
    if rtl {
        drop_x_dip <= arrow_center_x_dip
    } else {
        drop_x_dip >= arrow_center_x_dip
    }
}

/// Persists a tray app's visibility preference ("always shown" vs "hidden under arrow")
/// keyed by its stable identifier (surviving restarts rather than transient HWNDs).
/// Returns the new promoted state.
pub fn toggle_tray_pin_override(
    overrides: &mut HashMap<String, bool>,
    stable_id: &str,
    promoted: bool,
) -> bool {
    if !stable_id.is_empty() {
        overrides.insert(stable_id.to_string(), promoted);
    }
    promoted
}

/// Computes the visual zone rectangles `(Left, Center, Right)` inside a TopBar of width
/// `bar_width_dip` and height `bar_height_dip`, reserving optional right/left corner chrome
/// (e.g. Reset/Done pills) of width `reserved_corner_w`.
pub fn compute_edit_zone_rects(
    bar_left_dip: f32,
    bar_right_dip: f32,
    top_dip: f32,
    bottom_dip: f32,
    gap_dip: f32,
    rtl: bool,
) -> [(TopBarZone, D2D_RECT_F); 3] {
    let total_w = (bar_right_dip - bar_left_dip).max(120.0);
    let usable_w = (total_w - gap_dip * 2.0).max(90.0);
    // Optically balanced 35% Left / 26% Center / 39% Right (mirrors macOS status-heavy right side)
    let left_w = usable_w * 0.34;
    let center_w = usable_w * 0.24;
    let right_w = (usable_w - left_w - center_w).max(30.0);

    let r0 = D2D_RECT_F {
        left: bar_left_dip,
        top: top_dip,
        right: bar_left_dip + left_w,
        bottom: bottom_dip,
    };
    let r1 = D2D_RECT_F {
        left: r0.right + gap_dip,
        top: top_dip,
        right: r0.right + gap_dip + center_w,
        bottom: bottom_dip,
    };
    let r2 = D2D_RECT_F {
        left: r1.right + gap_dip,
        top: top_dip,
        right: (r1.right + gap_dip + right_w).min(bar_right_dip),
        bottom: bottom_dip,
    };

    if rtl {
        [
            (TopBarZone::Right, r0),
            (TopBarZone::Center, r1),
            (TopBarZone::Left, r2),
        ]
    } else {
        [
            (TopBarZone::Left, r0),
            (TopBarZone::Center, r1),
            (TopBarZone::Right, r2),
        ]
    }
}

/// Drop target resolved from the pointer's horizontal position during TopBar Edit Mode
/// or Settings Live TopBar Preview drag-and-drop.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EditDropTarget {
    pub zone: TopBarZone,
    /// Insert directly before this module in `zone`, or at the end of `zone` when `None`.
    pub before_id: Option<TopBarModuleId>,
    /// Horizontal coordinate (DIPs) where the crisp insertion indicator bar should be drawn.
    pub indicator_x_dip: f32,
}

/// Resolves which zone and insertion slot `cursor_x_dip` targets among the currently laid-out
/// `capsules` (`(module_id, zone, rect)`), ignoring `dragging_id` itself.
pub fn resolve_edit_drop_target(
    cursor_x_dip: f32,
    zone_rects: &[(TopBarZone, D2D_RECT_F); 3],
    capsules: &[(TopBarModuleId, TopBarZone, D2D_RECT_F)],
    dragging_id: TopBarModuleId,
) -> EditDropTarget {
    // 1. Pick the zone containing cursor_x_dip, or the closest zone if cursor is in a divider gap.
    let (target_zone, target_rect) = zone_rects
        .iter()
        .find(|(_, r)| cursor_x_dip >= r.left && cursor_x_dip <= r.right)
        .copied()
        .unwrap_or_else(|| {
            zone_rects
                .iter()
                .copied()
                .min_by(|(_, a), (_, b)| {
                    let da = ((a.left + a.right) * 0.5 - cursor_x_dip).abs();
                    let db = ((b.left + b.right) * 0.5 - cursor_x_dip).abs();
                    da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
                })
                .unwrap_or(zone_rects[0])
        });

    // 2. Gather sibling capsules in target_zone sorted left-to-right by their rect.left.
    let mut siblings: Vec<(TopBarModuleId, D2D_RECT_F)> = capsules
        .iter()
        .filter(|(id, z, _)| *z == target_zone && *id != dragging_id)
        .map(|(id, _, r)| (*id, *r))
        .collect();
    siblings.sort_by(|(_, a), (_, b)| {
        a.left
            .partial_cmp(&b.left)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    if siblings.is_empty() {
        let indicator_x = match target_zone {
            TopBarZone::Left => target_rect.left + 10.0,
            TopBarZone::Center => (target_rect.left + target_rect.right) * 0.5,
            TopBarZone::Right => target_rect.right - 10.0,
        };
        return EditDropTarget {
            zone: target_zone,
            before_id: None,
            indicator_x_dip: indicator_x,
        };
    }

    for (idx, (sib_id, sib_rect)) in siblings.iter().enumerate() {
        let mid = (sib_rect.left + sib_rect.right) * 0.5;
        if cursor_x_dip < mid {
            let indicator_x = if idx == 0 {
                (sib_rect.left - 3.0).max(target_rect.left + 3.0)
            } else {
                let prev_r = siblings[idx - 1].1;
                (prev_r.right + sib_rect.left) * 0.5
            };
            return EditDropTarget {
                zone: target_zone,
                before_id: Some(*sib_id),
                indicator_x_dip: indicator_x,
            };
        }
    }

    let last_r = siblings.last().map(|(_, r)| *r).unwrap_or(target_rect);
    let indicator_x = (last_r.right + 3.0).min(target_rect.right - 3.0);
    EditDropTarget {
        zone: target_zone,
        before_id: None,
        indicator_x_dip: indicator_x,
    }
}

/// Computes smooth horizontal neighbor displacement targets (in DIPs) when dragging a capsule
/// over `drop_target`, creating an Apple-style parting slot around `indicator_x_dip`.
pub fn compute_neighbor_shift_targets(
    capsules: &[(TopBarModuleId, TopBarZone, D2D_RECT_F)],
    dragging_id: TopBarModuleId,
    drop_target: EditDropTarget,
    spread_dip: f32,
) -> HashMap<TopBarModuleId, f32> {
    let mut shifts = HashMap::new();
    let half = (spread_dip * 0.5).clamp(4.0, 26.0);
    for (id, zone, rect) in capsules {
        if *id == dragging_id {
            continue;
        }
        if *zone != drop_target.zone {
            shifts.insert(*id, 0.0);
            continue;
        }
        let mid = (rect.left + rect.right) * 0.5;
        let delta = if mid < drop_target.indicator_x_dip {
            -half * 0.55
        } else {
            half * 0.85
        };
        shifts.insert(*id, delta);
    }
    shifts
}

#[cfg(test)]
mod tests {
    use super::*;
    use glass_core::{SpringConfig, TopBarModulesConfig};

    #[test]
    fn tray_expand_animation_width_opacity_and_180_rotation() {
        let collapsed = compute_tray_expand_layout(120.0, 0.0);
        assert_eq!(collapsed.visible_width_dip, 0.0);
        assert_eq!(collapsed.opacity, 0.0);
        assert_eq!(collapsed.arrow_rotation_deg, 0.0);
        assert_eq!(collapsed.slide_offset_dip, 8.0);

        let mid = compute_tray_expand_layout(120.0, 0.5);
        assert!((mid.visible_width_dip - 60.0).abs() < 0.01);
        assert!(mid.opacity > 0.4 && mid.opacity < 0.7);
        assert!((mid.arrow_rotation_deg - 90.0).abs() < 0.01);
        assert!((mid.slide_offset_dip - 4.0).abs() < 0.01);

        let expanded = compute_tray_expand_layout(120.0, 1.0);
        assert_eq!(expanded.visible_width_dip, 120.0);
        assert_eq!(expanded.opacity, 1.0);
        assert_eq!(expanded.arrow_rotation_deg, 180.0);
        assert_eq!(expanded.slide_offset_dip, 0.0);
    }

    #[test]
    fn tray_expand_spring_settles_to_zero_idle_and_snaps_on_reduced_motion() {
        let anim_on = glass_core::AnimationConfig {
            enabled: true,
            reduced_motion: false,
            ..Default::default()
        };
        let motion_on = MotionTokens::from_config(&anim_on, false);
        let mut spring = Spring::new(0.0, SpringConfig::SPRING_SNAPPY);

        let mut still = true;
        let mut steps = 0;
        while still && steps < 240 {
            still = step_tray_expand_spring(&mut spring, true, 1.0 / 60.0, &motion_on);
            steps += 1;
        }
        assert!(!still, "spring must settle for zero-idle CPU");
        assert!((spring.value - 1.0).abs() < 0.01);

        // Reduced motion must snap immediately in 0 extra frames
        let anim_off = glass_core::AnimationConfig {
            enabled: false,
            reduced_motion: true,
            ..Default::default()
        };
        let motion_reduced = MotionTokens::from_config(&anim_off, true);
        let moving = step_tray_expand_spring(&mut spring, false, 1.0 / 60.0, &motion_reduced);
        assert!(!moving);
        assert_eq!(spring.value, 0.0);
    }

    #[test]
    fn tray_drag_threshold_preserves_native_clicks_and_classifies_drop_side() {
        assert!(!exceeds_tray_drag_threshold(0.0, 0.0));
        assert!(!exceeds_tray_drag_threshold(3.0, 3.0)); // ~4.24 DIP < 5.5 DIP
        assert!(exceeds_tray_drag_threshold(5.5, 0.0));
        assert!(exceeds_tray_drag_threshold(4.0, 4.5)); // ~6.02 DIP >= 5.5 DIP

        // LTR: arrow at x=1200; left of arrow = hide under arrow (false), right = always show (true)
        assert!(!classify_tray_drop_promoted(
            1150.0, 14.0, 28.0, 1200.0, false
        ));
        assert!(classify_tray_drop_promoted(
            1240.0, 14.0, 28.0, 1200.0, false
        ));
        // Dragging down off TopBar always hides under arrow regardless of X
        assert!(!classify_tray_drop_promoted(
            1240.0, 50.0, 28.0, 1200.0, false
        ));

        // RTL: mirrored sides
        assert!(classify_tray_drop_promoted(
            1150.0, 14.0, 28.0, 1200.0, true
        ));
        assert!(!classify_tray_drop_promoted(
            1240.0, 14.0, 28.0, 1200.0, true
        ));
    }

    #[test]
    fn toggle_tray_pin_override_persists_by_stable_id() {
        let mut overrides = HashMap::new();
        assert!(!toggle_tray_pin_override(
            &mut overrides,
            "telegram.exe#1",
            false
        ));
        assert_eq!(overrides.get("telegram.exe#1"), Some(&false));

        assert!(toggle_tray_pin_override(
            &mut overrides,
            "telegram.exe#1",
            true
        ));
        assert_eq!(overrides.get("telegram.exe#1"), Some(&true));
    }

    #[test]
    fn edit_mode_drop_target_and_cross_zone_move() {
        let zones = compute_edit_zone_rects(10.0, 1010.0, 3.0, 25.0, 8.0, false);
        let capsules = vec![
            (
                TopBarModuleId::Logo,
                TopBarZone::Left,
                D2D_RECT_F {
                    left: 16.0,
                    top: 4.0,
                    right: 56.0,
                    bottom: 24.0,
                },
            ),
            (
                TopBarModuleId::Wifi,
                TopBarZone::Right,
                D2D_RECT_F {
                    left: 700.0,
                    top: 4.0,
                    right: 760.0,
                    bottom: 24.0,
                },
            ),
            (
                TopBarModuleId::Clock,
                TopBarZone::Right,
                D2D_RECT_F {
                    left: 770.0,
                    top: 4.0,
                    right: 860.0,
                    bottom: 24.0,
                },
            ),
        ];

        // Drag Clock into Center zone (empty)
        let center_mid = (zones[1].1.left + zones[1].1.right) * 0.5;
        let drop_center =
            resolve_edit_drop_target(center_mid, &zones, &capsules, TopBarModuleId::Clock);
        assert_eq!(drop_center.zone, TopBarZone::Center);
        assert_eq!(drop_center.before_id, None);

        // Drag Clock before Wifi in Right zone
        let drop_before_wifi =
            resolve_edit_drop_target(710.0, &zones, &capsules, TopBarModuleId::Clock);
        assert_eq!(drop_before_wifi.zone, TopBarZone::Right);
        assert_eq!(drop_before_wifi.before_id, Some(TopBarModuleId::Wifi));

        // Apply cross-zone move to TopBarModulesConfig
        let mut cfg = TopBarModulesConfig::default_minimal();
        assert!(cfg.move_module_before_or_end(
            TopBarModuleId::Clock.as_str(),
            drop_center.zone,
            drop_center.before_id.map(|m| m.as_str()),
        ));
        assert_eq!(cfg.zone_of(TopBarModuleId::Clock), TopBarZone::Center);
        assert!(cfg.is_clock_centered());

        // Move Wifi to Left zone before Logo
        let drop_left = resolve_edit_drop_target(20.0, &zones, &capsules, TopBarModuleId::Wifi);
        assert_eq!(drop_left.zone, TopBarZone::Left);
        assert_eq!(drop_left.before_id, Some(TopBarModuleId::Logo));
        assert!(cfg.move_module_before_or_end(
            TopBarModuleId::Wifi.as_str(),
            drop_left.zone,
            drop_left.before_id.map(|m| m.as_str()),
        ));
        let left_order = cfg.zone_ordered(TopBarZone::Left);
        assert_eq!(left_order[0], TopBarModuleId::Wifi);
        assert_eq!(left_order[1], TopBarModuleId::Logo);

        // Neighbor shifts push Wifi right when dropping before Wifi
        let shifts = compute_neighbor_shift_targets(
            &capsules,
            TopBarModuleId::Clock,
            drop_before_wifi,
            24.0,
        );
        assert!(shifts.get(&TopBarModuleId::Wifi).copied().unwrap_or(0.0) > 0.0);
        assert_eq!(
            shifts.get(&TopBarModuleId::Logo).copied().unwrap_or(99.0),
            0.0
        );
    }
}
