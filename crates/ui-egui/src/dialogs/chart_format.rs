//! Format Data Series › Fill: a theme colour for a series, or for one of its data points.

use craft::i18n::Word;
use craft::ui::contract::Bind;
use craft::ui::dialog::DialogHost;
use craft::ui::patterns::form_dialogs::{DialogFields, FieldValue, HostedParamDialog, Param, ParamDialog, ParamKind, ParamLayout, ParamResult};
use craft::ui::runtime::env::Label;
use serde_json::{Value, json};

use super::chart_titles::selected_chart;

/// The fills offered: `chart.format`'s scheme slot names, or `auto` for the theme's automatic colour.
const FILLS: [(&str, &str); 11] = [
    ("auto", "Automatic"),
    ("accent1", "Accent 1"),
    ("accent2", "Accent 2"),
    ("accent3", "Accent 3"),
    ("accent4", "Accent 4"),
    ("accent5", "Accent 5"),
    ("accent6", "Accent 6"),
    ("dk1", "Text 1"),
    ("lt1", "Background 1"),
    ("dk2", "Text 2"),
    ("lt2", "Background 2"),
];

pub(crate) fn open(app: &crate::SlideApp, ctx: &egui::Context, _params: &Value) -> HostedParamDialog {
    let Some((c, id)) = selected_chart(app) else {
        return HostedParamDialog::new(ctx, "chartFormat", DialogFields::new(), |fields| {
            let note = Param::read_only_text("note", "", Word::plain(tl!("Select a chart first."))).full_width();
            ParamDialog::new("chartFormat", Word::plain(tl!("Format Data Series")), vec![note])
                .values(Bind::bound(fields))
                .layout(ParamLayout::Document)
                .close_unchanged(true)
        });
    };
    let series: Vec<(String, String)> = c.series.iter().enumerate().map(|(i, s)| (i.to_string(), s.name.clone())).collect();
    let points: Vec<(String, String)> = c.categories.iter().enumerate().map(|(i, n)| (i.to_string(), n.clone())).collect();
    let fields = DialogFields::from_pairs([("id", FieldValue::Int(i64::from(id.0)))]);
    // The rows are built on each pass, so their translated labels follow a language switch.
    HostedParamDialog::new(ctx, "chartFormat", fields, move |fields| {
        let series_rows: Vec<(String, Label)> = series.iter().map(|(k, n)| (k.clone(), Label::from(n.clone()))).collect();
        let mut point_rows: Vec<(String, Label)> = vec![("all".to_owned(), Label::from(tl!("All data points").to_owned()))];
        point_rows.extend(points.iter().map(|(k, n)| (k.clone(), Label::from(n.clone()))));
        let fills: Vec<(String, Label)> = FILLS.iter().map(|(k, n)| ((*k).to_owned(), Label::from(tl!(*n)))).collect();
        let rows = vec![
            Param::new("id", "", ParamKind::int(None, None, i64::from(id.0))).shown(false),
            Param::new("series", Word::plain(tl!("Series:")), ParamKind::choice(series_rows, Some("0".to_owned()))).not_remembered(),
            Param::new("point", Word::plain(tl!("Data point:")), ParamKind::choice(point_rows, Some("all".to_owned()))).not_remembered(),
            Param::new("fill", Word::plain(tl!("Fill")), ParamKind::choice(fills, Some("accent1".to_owned()))),
        ];
        ParamDialog::new("chartFormat", Word::plain(tl!("Format Data Series")), rows)
            .values(Bind::bound(fields))
            .layout(ParamLayout::Document)
            .caption_column(true)
    })
}

/// Colours the chosen series (or one data point of it) through `chart.format`.
pub(crate) fn finish(app: &mut crate::SlideApp, result: &ParamResult, _host: &mut DialogHost) -> Result<(), String> {
    let Some(id) = result.fields.int("id") else { return Ok(()) };
    let series = result.fields.text("series").and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
    let fill = match result.fields.text("fill") {
        None | Some("auto") => Value::Null,
        Some(slot) => json!(slot),
    };
    let mut p = json!({"id": id, "series": series, "fill": fill});
    if let Some(point) = result.fields.text("point").and_then(|s| s.parse::<u64>().ok()) {
        p["point"] = json!(point);
    }
    app.run("chart.format", p).map(|_| ())
}
