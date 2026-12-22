//! Labels in different sizes or fonts on one text line.
//!
//! In a centred row egui centres every label by its height. The text line of a small label then
//! lies above that of a larger one beside it: about 2 pixels for a 12-point read-out next to a
//! 15-point name. [`beside`] draws the small one on its neighbour's line.

use eframe::egui::{
    emath::TSTransform, vec2, FontId, Galley, RichText, TextStyle, TextWrapMode, Ui, WidgetText,
};

/// How far the text line of a one-line label lies below the label's middle.
fn below_middle(label: &Galley) -> f32 {
    label.rows[0].glyphs[0].pos.y - label.size().y * 0.5
}

/// Draws what `add` adds, one-line text in `font`, on the text line of its `neighbour`.
/// Both stand in a row laid out with `Align::Center`. Only the drawing moves, by a pixel or two;
/// sizes, spacing and tap areas stay.
pub fn beside<R>(
    ui: &mut Ui,
    neighbour: &Galley,
    font: &FontId,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    // Laid out as `ui.label` does it, so the pixel rounding is the same.
    let own = WidgetText::from(RichText::new("0").font(font.clone())).into_galley(
        ui,
        Some(TextWrapMode::Extend),
        f32::INFINITY,
        TextStyle::Body,
    );
    let down = below_middle(neighbour) - below_middle(&own);
    ui.with_visual_transform(TSTransform::from_translation(vec2(0.0, down)), add)
        .inner
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{
        self, emath::GuiRounding, epaint::ClippedShape, text::LayoutJob, Align, Color32, Context,
        Layout, RawInput, Shape,
    };

    /// Where the text line of each drawn text ends up, in screen pixels.
    fn text_lines(shapes: &[ClippedShape], pixels_per_point: f32) -> Vec<(String, f32)> {
        shapes
            .iter()
            .filter_map(|s| match &s.shape {
                Shape::Text(t) => {
                    // As the tessellator does it: the label's corner goes to a whole pixel first.
                    let top = t.pos.round_to_pixels(pixels_per_point).y;
                    let line = top + t.galley.rows[0].glyphs[0].pos.y;
                    Some((t.galley.text().to_owned(), line * pixels_per_point))
                }
                _ => None,
            })
            .collect()
    }

    /// Draws a 15-point name with `font` read-outs beside it, in a centred 40-point row.
    fn row(pixels_per_point: f32, font: &FontId, level: bool) -> Vec<(String, f32)> {
        let ctx = Context::default();
        ctx.set_pixels_per_point(pixels_per_point);
        crate::fonts::install(&ctx);
        let name = LayoutJob::simple_singleline(
            "OpenRig".to_owned(),
            FontId::proportional(15.0),
            Color32::WHITE,
        );
        let mut lines = Vec::new();
        // Fonts and scale apply from the second frame.
        for _ in 0..2 {
            let out = ctx.run(RawInput::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.allocate_ui_with_layout(
                        vec2(400.0, 40.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            let name = ui.fonts(|f| f.layout_job(name.clone()));
                            ui.label(name.clone());
                            let text = RichText::new("54% CPU").font(font.clone());
                            if level {
                                beside(ui, &name, font, |ui| ui.label(text));
                            } else {
                                ui.label(text);
                            }
                        },
                    );
                });
            });
            lines = text_lines(&out.shapes, pixels_per_point);
        }
        assert_eq!(lines.len(), 2, "{lines:?}");
        lines
    }

    #[test]
    fn a_smaller_read_out_shares_the_names_text_line() {
        for font in [
            FontId::monospace(12.0),
            FontId::monospace(10.5),
            FontId::proportional(12.0),
        ] {
            for scale in [1.0, 1.25, 1.5, 2.0, 2.625, 3.0] {
                let lines = row(scale, &font, true);
                let off = (lines[0].1 - lines[1].1).abs();
                assert!(
                    off <= 1.01,
                    "{font:?} at {scale}: {off} px apart, {lines:?}"
                );
            }
        }
        // To the pixel where a point is a pixel (most monitors).
        let lines = row(1.0, &FontId::monospace(12.0), true);
        assert_eq!(lines[0].1, lines[1].1, "{lines:?}");
    }

    /// The reason this module exists; if egui ever aligns text lines itself, it can go.
    #[test]
    fn egui_alone_leaves_it_higher() {
        let lines = row(1.0, &FontId::monospace(12.0), false);
        assert!(lines[0].1 - lines[1].1 >= 1.0, "{lines:?}");
    }
}
