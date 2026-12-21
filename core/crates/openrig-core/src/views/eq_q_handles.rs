//! Shared Bezier-style horizontal Q (width) drag handles for EQ graph nodes.
//!
//! Used by both [`super::dyneq_graph`] (Dynamic EQ) and [`super::eq_panel`] (3/5/10-band
//! Parametric EQ) so dragging width feels identical everywhere. 100% hardware-agnostic.

use eframe::egui::{self, pos2, vec2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke};

/// Minimum Q value mapped to `q_cc = 0` (widest bell/shelf).
pub const Q_MIN: f32 = 0.4;
/// Maximum Q value mapped to `q_cc = 127` (narrowest bell/shelf).
pub const Q_MAX: f32 = 10.0;

/// Minimum handle distance from the node center (px). Clears the `20x20` center node hit box
/// even at `Q = 10.0` so the handle and node hit boxes never overlap.
pub const MIN_ARM_PX: f32 = 19.0;

/// Inverse of `q_cc_to_q(cc) = 0.4 * 25^(cc/127)`: maps `q` in `[Q_MIN, Q_MAX]` to `0..=127`.
pub fn q_to_q_cc(q: f32) -> u8 {
    let clamped = q.clamp(Q_MIN, Q_MAX);
    let norm = (clamped / Q_MIN).ln() / (Q_MAX / Q_MIN).ln();
    (norm * 127.0).round().clamp(0.0, 127.0) as u8
}

/// Horizontal handle arm length (px) for `q` on a graph of width `rect_width`.
/// Lower Q (wider bandwidth) yields a longer arm.
pub fn arm_px_for_q(rect_width: f32, q: f32) -> f32 {
    let q_norm = ((q.clamp(Q_MIN, Q_MAX) / Q_MIN).ln() / (Q_MAX / Q_MIN).ln()).clamp(0.0, 1.0);
    let max_arm = (rect_width * 0.22).clamp(58.0, 115.0);
    MIN_ARM_PX + (1.0 - q_norm) * (max_arm - MIN_ARM_PX)
}

/// Inverse of [`arm_px_for_q`]: maps horizontal distance `arm_px` from the node center back to
/// `Q` in `[Q_MIN, Q_MAX]`.
pub fn q_for_arm_px(rect_width: f32, arm_px: f32) -> f32 {
    let max_arm = (rect_width * 0.22).clamp(58.0, 115.0);
    let span = (max_arm - MIN_ARM_PX).max(1.0);
    let q_norm = (1.0 - (arm_px - MIN_ARM_PX) / span).clamp(0.0, 1.0);
    (Q_MIN * (Q_MAX / Q_MIN).powf(q_norm)).clamp(Q_MIN, Q_MAX)
}

/// Returns `true` if `pos` falls inside either visible Q-handle hit box flanking `center`.
/// Callers use this so unselected neighbor nodes yield pointer hits to the selected band's handles.
pub fn handles_contain(rect: Rect, center: Pos2, q: f32, pos: Pos2) -> bool {
    let arm = arm_px_for_q(rect.width(), q);
    [-1.0_f32, 1.0_f32].into_iter().any(|side| {
        let tip = pos2(center.x + side * arm, center.y);
        rect.expand(2.0).contains(tip) && Rect::from_center_size(tip, vec2(18.0, 18.0)).contains(pos)
    })
}

/// Draws and interacts a pair of horizontal Bezier-style Q-width handles flanking `center`.
///
/// Returns `Some(new_q)` when either handle is dragged or double-clicked to reset to `default_q`.
/// Handles whose tip falls outside `rect.expand(2.0)` are skipped so the opposite on-canvas
/// handle stays draggable even at 20 Hz or 20 kHz.
#[allow(clippy::too_many_arguments)]
pub fn show_q_handles(
    ui: &mut egui::Ui,
    p: &egui::Painter,
    rect: Rect,
    id: egui::Id,
    center: Pos2,
    node_r: f32,
    q: f32,
    default_q: f32,
    color: Color32,
) -> Option<f32> {
    let arm = arm_px_for_q(rect.width(), q);
    // Keep handle interactive while actively dragged even if its tip moves past the canvas edge.
    let mut edited: Option<f32> = None;
    let mut any_dragged = false;
    let mut shown_q = q;

    for (idx, side) in [-1.0_f32, 1.0_f32].into_iter().enumerate() {
        let handle_id = id.with(("q_handle", idx as u8));
        let is_dragging = ui.ctx().is_being_dragged(handle_id);
        let tip = pos2(center.x + side * arm, center.y);
        let on_canvas = rect.expand(2.0).contains(tip);
        if !on_canvas && !is_dragging {
            continue;
        }
        let hit = Rect::from_center_size(tip, vec2(18.0, 18.0));
        let resp = ui.interact(hit, handle_id, Sense::click_and_drag());
        if resp.hovered() || resp.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }

        if resp.double_clicked() {
            let next = default_q.clamp(Q_MIN, Q_MAX);
            edited = Some(next);
            shown_q = next;
        } else if resp.dragged() {
            any_dragged = true;
            if let Some(ptr) = resp.interact_pointer_pos() {
                let dx = (ptr.x - center.x) * side;
                let next = q_for_arm_px(rect.width(), dx);
                edited = Some(next);
                shown_q = next;
            }
        }

        if on_canvas {
            // Tangent stem from node rim to handle knob.
            let stem_start = pos2(center.x + side * (node_r + 2.0), center.y);
            let stem_end = pos2(tip.x - side * 4.5, tip.y);
            if (stem_end.x - stem_start.x) * side > 0.5 {
                p.line_segment(
                    [stem_start, stem_end],
                    Stroke::new(1.25_f32, color.gamma_multiply(0.75)),
                );
            }

            // Bezier control knob.
            let active = resp.hovered() || resp.dragged();
            let knob_r = if active { 5.5 } else { 4.5 };
            let core = if resp.dragged() {
                color.gamma_multiply(0.55)
            } else {
                Color32::from_rgb(20, 22, 28)
            };
            p.circle_filled(tip, knob_r, core);
            p.circle_stroke(tip, knob_r, Stroke::new(1.6_f32, color));

            resp.on_hover_text(format!(
                "Q {:.2}\nDrag horizontally: adjust width (Q) · Double-click: reset Q",
                q
            ));
        }
    }

    if any_dragged {
        let badge_y = if center.y > rect.top() + 26.0 {
            center.y - 16.0
        } else {
            center.y + 16.0
        };
        let label = format!("Q {:.2}", shown_q);
        let galley = p.layout_no_wrap(label, FontId::monospace(10.0), Color32::WHITE);
        let pad = vec2(6.0, 2.5);
        let badge_rect = Rect::from_center_size(pos2(center.x, badge_y), galley.size() + pad * 2.0);
        p.rect_filled(
            badge_rect,
            CornerRadius::same(4),
            Color32::from_rgba_unmultiplied(16, 18, 24, 228),
        );
        p.rect_stroke(
            badge_rect,
            CornerRadius::same(4),
            Stroke::new(1.0_f32, color.gamma_multiply(0.8)),
            egui::StrokeKind::Inside,
        );
        p.galley(badge_rect.min + pad, galley, Color32::WHITE);
    }

    edited
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q_cc_to_q(cc: u8) -> f32 {
        Q_MIN * (Q_MAX / Q_MIN).powf((cc & 0x7F) as f32 / 127.0)
    }

    #[test]
    fn q_to_q_cc_round_trips_every_cc_value() {
        for cc in 0u8..=127 {
            assert_eq!(q_to_q_cc(q_cc_to_q(cc)), cc, "round-trip failed for cc={cc}");
        }
        assert_eq!(q_to_q_cc(0.01), 0);
        assert_eq!(q_to_q_cc(99.0), 127);
    }

    #[test]
    fn arm_px_round_trips_and_is_monotonic() {
        for width in [260.0_f32, 480.0, 800.0] {
            let mut prev_arm = f32::INFINITY;
            for q in [0.4_f32, 0.71, 1.0, 1.41, 2.5, 5.0, 10.0] {
                let arm = arm_px_for_q(width, q);
                assert!(arm >= MIN_ARM_PX - 1e-4, "arm={arm} < MIN_ARM_PX");
                assert!(
                    arm < prev_arm,
                    "wider Q must have shorter arm: q={q} arm={arm} prev={prev_arm}"
                );
                prev_arm = arm;
                let back = q_for_arm_px(width, arm);
                assert!(
                    (back - q).abs() / q < 1e-3,
                    "width={width} q={q} arm={arm} back={back}"
                );
            }
            // Dragging past the node center clamps to Q_MAX (never flips).
            assert!((q_for_arm_px(width, -25.0) - Q_MAX).abs() < 1e-4);
            assert!((q_for_arm_px(width, 999.0) - Q_MIN).abs() < 1e-4);
        }
    }

    #[test]
    fn dragging_edge_handle_past_canvas_keeps_drag_alive() {
        let ctx = egui::Context::default();
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 160.0));
        let center = pos2(rect.right() - 48.0, 80.0);
        let start_q = 4.0_f32;
        let start_arm = arm_px_for_q(rect.width(), start_q);
        let r_tip = pos2(center.x + start_arm, center.y);
        assert!(rect.contains(r_tip), "start tip must be on canvas: {r_tip:?} vs {rect:?}");

        let run_frame = |t: f64, events: Vec<egui::Event>, q: f32| -> Option<f32> {
            let mut got = None;
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(500.0, 200.0))),
                time: Some(t),
                events,
                ..Default::default()
            };
            let _ = ctx.run(raw, |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::NONE)
                    .show(ctx, |ui| {
                        let p = ui.painter().with_clip_rect(rect);
                        got = show_q_handles(
                            ui,
                            &p,
                            rect,
                            egui::Id::new("edge_q_drag_test"),
                            center,
                            9.5,
                            q,
                            1.41,
                            Color32::WHITE,
                        );
                    });
            });
            got
        };

        let _ = run_frame(0.0, vec![], start_q);
        let _ = run_frame(
            0.05,
            vec![
                egui::Event::PointerMoved(r_tip),
                egui::Event::PointerButton {
                    pos: r_tip,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: Default::default(),
                },
            ],
            start_q,
        );
        // Drag far past the right edge so the tip for the new low Q is off-canvas.
        let far_out = pos2(rect.right() + 80.0, center.y);
        let q_out = run_frame(0.08, vec![egui::Event::PointerMoved(far_out)], start_q)
            .expect("drag past edge must still return Q");
        assert!(q_out < start_q);
        // Next frame with updated off-canvas Q: dragging back inward must stay alive!
        let back_in = pos2(center.x + 22.0, center.y);
        let q_back = run_frame(0.11, vec![egui::Event::PointerMoved(back_in)], q_out)
            .expect("same drag returning from off-canvas must stay alive");
        assert!(
            q_back > start_q,
            "expected narrower Q returning inward, got {q_back} vs {start_q}"
        );
    }
}
