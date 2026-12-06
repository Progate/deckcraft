//! Review › Check Accessibility › Reading Order: the slide's objects in the order a screen reader reads them.

use super::{SlideApp, Ui, json, run};

/// The slide's objects in the order a screen reader reads them, which is their order on the slide (`spTree`).
/// Moving one earlier sends it backward one step; later brings it forward.
pub(super) fn reading_order(app: &mut SlideApp, ui: &mut Ui) {
    let Some(st) = app.session.active() else { return };
    let rows: Vec<(deckcraft_model::ShapeId, String, bool)> = st
        .shapes()
        .iter()
        .map(|s| {
            let text = s.text.as_ref().map(|t| t.text()).unwrap_or_default();
            let label = if text.trim().is_empty() {
                s.name.clone()
            } else {
                format!("{} — {}", s.name, text.lines().next().unwrap_or("").chars().take(30).collect::<String>())
            };
            (s.id, label, st.selection.shapes.contains(&s.id))
        })
        .collect();
    ui.label(egui::RichText::new(tl!("Objects are read in this order, from the top.")).small());
    ui.add_space(4.0);
    let n = rows.len();
    for (k, (id, label, selected)) in rows.into_iter().enumerate() {
        ui.horizontal(|ui| {
            ui.label(format!("{}", k + 1));
            if ui.selectable_label(selected, label).clicked() {
                run(app, "edit.select", json!({"ids": [id.0]}));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.add_enabled(k + 1 < n, egui::Button::new("▼")).on_hover_text(tl!("Move Down")).clicked() {
                    run(app, "arrange.bringForward", json!({"ids": [id.0]}));
                }
                if ui.add_enabled(k > 0, egui::Button::new("▲")).on_hover_text(tl!("Move Up")).clicked() {
                    run(app, "arrange.sendBackward", json!({"ids": [id.0]}));
                }
            });
        });
    }
}
