use super::arrange::arrange_group;
use super::insert::chart_menu_types;
use super::{Icon, SlideApp, Value, json};
use craft::menu::ribbon::{RibbonGroup, RibbonRow};
use craft::ui::buttons::{Arrangement, Button};
use craft::ui::contract::{Props as _, Show as _, ShowContainer as _, Trigger};
use craft::ui::controls::disclosure::DisclosureGlyph;
use craft::ui::display::Divider;
use craft::ui::menu::{Menu, MenuItem};
use craft::ui::runtime::commands::CommandRef;

/// The selected chart: its shape id and a copy of its data.
fn selected_chart(app: &SlideApp) -> Option<(deckcraft_model::ShapeId, deckcraft_model::chart::Chart)> {
    let st = app.session.active()?;
    st.selected_shapes().into_iter().find_map(|s| match &s.kind {
        deckcraft_model::ShapeKind::Chart(c) => Some((s.id, (**c).clone())),
        _ => None,
    })
}

/// A check row of Add Chart Element's menus: `chart` context, where "Gridlines", "Top"… name chart parts.
fn chart_item(ui: &mut egui::Ui, label: &'static str, on: bool) -> bool {
    MenuItem::new(crate::i18n::tc("chart", label)).check(on).show(ui).ran
}

/// Chart Design › Chart Layouts: Add Chart Element (axis titles, chart title, data labels,
/// gridlines, legend), Format Data Series and Quick Layout, through `chart.options`,
/// `chart.format` and `chart.quickLayout`.
fn chart_layouts_group(app: &mut SlideApp, row: &mut RibbonRow<'_>) {
    let chart = selected_chart(app);
    let id = chart.as_ref().map(|(id, _)| id.0);
    let on = chart.is_some();
    row.group(RibbonGroup::new("chart.layouts", tl!("Chart Layouts"), Icon::ChartElements.id().into()), |ui| {
        // `chart.options` parameters picked in a menu, run after it is drawn.
        let mut set: Option<Value> = None;
        let mut dialog: Option<&str> = None;
        let opener = Button::new(tl!("Add Chart\nElement"))
            .icon(Icon::ChartElements.id())
            .arrangement(Arrangement::Stacked)
            .trailing_icon(DisclosureGlyph::menu_button())
            .enabled(on)
            .show(ui);
        if let Some((_, c)) = &chart {
            Menu::new(tl!("Add Chart Element")).opened_by(&opener.response, Trigger::Click).show(ui, |ui, cx| {
                if MenuItem::new(tl!("Edit Titles…")).show(ui).ran {
                    dialog = Some("chartTitles");
                }
                Divider::horizontal().show(ui);
                Menu::submenu_row(ui, tl!("Axis Titles"), |ui, _| {
                    if chart_item(ui, "Primary Horizontal", c.axis_titles.0.is_some()) {
                        set = Some(json!({"xAxisTitle": if c.axis_titles.0.is_some() { Value::Null } else { json!(tl!("Axis Title")) }}));
                    }
                    if chart_item(ui, "Primary Vertical", c.axis_titles.1.is_some()) {
                        set = Some(json!({"yAxisTitle": if c.axis_titles.1.is_some() { Value::Null } else { json!(tl!("Axis Title")) }}));
                    }
                });
                Menu::submenu_row(ui, tl!("Chart Title"), |ui, _| {
                    if chart_item(ui, "None", c.title.is_none()) {
                        set = Some(json!({"title": null}));
                    }
                    if chart_item(ui, "Above Chart", c.title.is_some()) {
                        set = Some(json!({"title": c.title.clone().unwrap_or_else(|| tl!("Chart Title").into())}));
                    }
                });
                Menu::submenu_row(ui, tl!("Data Labels"), |ui, _| {
                    if chart_item(ui, "None", !c.data_labels) {
                        set = Some(json!({"dataLabels": false}));
                    }
                    if chart_item(ui, "Show", c.data_labels) {
                        set = Some(json!({"dataLabels": true}));
                    }
                });
                Menu::submenu_row(ui, crate::i18n::tc("chart", "Gridlines"), |ui, _| {
                    if chart_item(ui, "Primary Major Horizontal", c.gridlines) {
                        set = Some(json!({"gridlines": !c.gridlines}));
                    }
                    if chart_item(ui, "Primary Minor Horizontal", c.minor_gridlines) {
                        set = Some(json!({"minorGridlines": !c.minor_gridlines}));
                    }
                });
                Menu::submenu_row(ui, crate::i18n::tc("chart", "Legend"), |ui, _| {
                    for (label, pos) in [("None", None), ("Right", Some("r")), ("Top", Some("t")), ("Left", Some("l")), ("Bottom", Some("b"))] {
                        if chart_item(ui, label, c.legend.as_deref() == pos) {
                            set = Some(json!({"legend": pos}));
                        }
                    }
                });
                if set.is_some() || dialog.is_some() {
                    cx.request_close();
                }
            });
        }
        if Button::new(tl!("Format Data\nSeries")).icon(Icon::ChartStyles.id()).arrangement(Arrangement::Stacked).enabled(on).show(ui).clicked() {
            dialog = Some("chartFormat");
        }
        let quick = Button::new(tl!("Quick\nLayout"))
            .icon(Icon::Layout.id())
            .arrangement(Arrangement::Stacked)
            .trailing_icon(DisclosureGlyph::menu_button())
            .enabled(on)
            .show(ui);
        let mut layout = None;
        Menu::new(tl!("Quick Layout")).opened_by(&quick.response, Trigger::Click).show(ui, |ui, _| {
            for n in 1..=deckcraft_engine::cmd::insert::QUICK_LAYOUTS.len() {
                if MenuItem::new(crate::i18n::fmt(tl!("Layout {n}"), &[("n", &n.to_string())])).show(ui).ran {
                    layout = Some(n);
                }
            }
        });
        if let Some(mut p) = set {
            p["id"] = json!(id);
            let _ = app.run("chart.options", p);
        }
        if let Some(n) = layout {
            let _ = app.run("chart.quickLayout", json!({"layout": n, "id": id}));
        }
        if let Some(dialog) = dialog {
            let _ = app.run("app.dialog", json!({"id": dialog}));
        }
    });
}

/// Opens the chart's editing and arrangement groups.
pub(crate) fn chart_design(app: &mut SlideApp, row: &mut RibbonRow<'_>) {
    chart_layouts_group(app, row);
    row.group(RibbonGroup::new("chart.design", tl!("Chart"), Icon::ChangeChartType.id().into()), |ui| {
        let opener = Button::new(tl!("Change Chart Type"))
            .icon(Icon::ChangeChartType.id())
            .arrangement(Arrangement::Stacked)
            .trailing_icon(DisclosureGlyph::menu_button())
            .show(ui);
        Menu::new(tl!("Change Chart Type")).opened_by(&opener.response, Trigger::Click).show(ui, |ui, cx| {
            let id = app.session.active().and_then(|d| d.selection.shapes.first().copied());
            for kind in chart_menu_types() {
                let Some(kind) = kind else {
                    Divider::horizontal().show(ui);
                    continue;
                };
                let mut params = json!({"type": format!("{kind:?}")});
                if let Some(id) = id {
                    params["id"] = json!(id.0);
                }
                if MenuItem::command(CommandRef::with_params("chart.type", params)).label(crate::i18n::tc("chart", kind.label())).show(ui).ran {
                    cx.request_close();
                }
            }
        });
        Button::command(CommandRef::with_params("app.dialog", json!({"id": "chartData"})))
            .icon(Icon::EditData.id())
            .label(tl!("Edit Data"))
            .arrangement(Arrangement::Stacked)
            .show(ui);
    });
    arrange_group(app, row);
}
