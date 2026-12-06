//! Chart Design › Add Chart Element › Chart Title / Axis Titles › More Options: the titles as
//! text. An empty field removes that title.

use craft::i18n::Word;
use craft::ui::contract::Bind;
use craft::ui::dialog::DialogHost;
use craft::ui::patterns::form_dialogs::{DialogFields, FieldValue, HostedParamDialog, Param, ParamDialog, ParamKind, ParamLayout, ParamResult};
use serde_json::{Value, json};

/// The selected chart and its shape id.
pub(super) fn selected_chart(app: &crate::SlideApp) -> Option<(deckcraft_model::chart::Chart, deckcraft_model::ShapeId)> {
    app.session.active().and_then(|s| {
        s.selected_shapes()
            .into_iter()
            .find_map(|x| if let deckcraft_model::ShapeKind::Chart(c) = &x.kind { Some(((**c).clone(), x.id)) } else { None })
    })
}

/// A chart without axes (pie, doughnut) has only its title.
fn has_axes(c: &deckcraft_model::chart::Chart) -> bool {
    !matches!(c.kind, deckcraft_model::chart::ChartType::Pie | deckcraft_model::chart::ChartType::Doughnut)
}

pub(crate) fn open(app: &crate::SlideApp, ctx: &egui::Context, _params: &Value) -> HostedParamDialog {
    let Some((c, id)) = selected_chart(app) else {
        return HostedParamDialog::new(ctx, "chartTitles", DialogFields::new(), |fields| {
            let note = Param::read_only_text("note", "", Word::plain(tl!("Select a chart first."))).full_width();
            ParamDialog::new("chartTitles", Word::plain(tl!("Chart Titles")), vec![note])
                .values(Bind::bound(fields))
                .layout(ParamLayout::Document)
                .close_unchanged(true)
        });
    };
    let axes = has_axes(&c);
    let fields = DialogFields::from_pairs([("id", FieldValue::Int(i64::from(id.0)))]);
    let (title, x, y) =
        (c.title.clone().unwrap_or_default(), c.axis_titles.0.clone().unwrap_or_default(), c.axis_titles.1.clone().unwrap_or_default());
    // The rows are built on each pass, so their translated labels follow a language switch.
    HostedParamDialog::new(ctx, "chartTitles", fields, move |fields| {
        let mut rows = vec![
            Param::new("id", "", ParamKind::int(None, None, i64::from(id.0))).shown(false),
            Param::new("title", Word::plain(tl!("Chart title:")), ParamKind::text(title.clone())).not_remembered(),
        ];
        if axes {
            rows.push(Param::new("x", Word::plain(tl!("Horizontal axis title:")), ParamKind::text(x.clone())).not_remembered());
            rows.push(Param::new("y", Word::plain(tl!("Vertical axis title:")), ParamKind::text(y.clone())).not_remembered());
        }
        ParamDialog::new("chartTitles", Word::plain(tl!("Chart Titles")), rows)
            .values(Bind::bound(fields))
            .layout(ParamLayout::Document)
            .caption_column(true)
    })
}

/// Sets the titles through `chart.options`; an empty field sends null, which removes the title.
pub(crate) fn finish(app: &mut crate::SlideApp, result: &ParamResult, _host: &mut DialogHost) -> Result<(), String> {
    let Some(id) = result.fields.int("id") else { return Ok(()) };
    let value = |key: &str| match result.fields.text(key) {
        Some(t) if !t.trim().is_empty() => json!(t),
        _ => Value::Null,
    };
    let mut p = json!({"id": id, "title": value("title")});
    if result.fields.contains("x") {
        p["xAxisTitle"] = value("x");
        p["yAxisTitle"] = value("y");
    }
    app.run("chart.options", p).map(|_| ())
}
