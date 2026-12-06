//! Format Data Series › Fill: a theme colour or a `#rrggbb` colour for a series, or for one of its
//! data points. As in PowerPoint's Format pane the fill applies as soon as it is chosen, so one
//! visit can colour several series one after another; the accept button is Close.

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
    let fields = DialogFields::from_pairs([("id", FieldValue::Int(i64::from(id.0))), ("hex", FieldValue::Text(String::new()))]);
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
            Param::new("hex", Word::plain(tl!("More Colors… #")), ParamKind::text("")).not_remembered(),
        ];
        ParamDialog::new("chartFormat", Word::plain(tl!("Format Data Series")), rows)
            .values(Bind::bound(fields))
            .layout(ParamLayout::Document)
            .caption_column(true)
            .ok_label(Word::plain(tl!("Close")).into())
            // Enter after typing a colour applies it and keeps the dialog open for the next series
            // (an exercise colours two series in one visit); closing on Enter ended the visit early.
            .shaped(|dialog| dialog.close_on_enter(false))
    })
}

/// `text` as `chart.format`'s hex fill ("BFBFBF"), when it is six hex digits (a leading `#` allowed).
fn hex_fill(text: &str) -> Option<String> {
    let hex = text.trim().trim_start_matches('#');
    (hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit())).then(|| hex.to_ascii_uppercase())
}

/// The fields whose last applied values are kept beside them (as `applied.<key>`).
const TRACKED: [&str; 4] = ["series", "point", "fill", "hex"];

/// The `chart.format` call for what changed in `fields` since the values in `applied.*`, if any.
/// Choosing another series or data point applies nothing: it only picks what the next fill colours.
fn pending_format(fields: &DialogFields) -> Option<Value> {
    let id = fields.int("id")?;
    let now = |key: &str| fields.text(key).unwrap_or_default().to_owned();
    let was = |key: &str| fields.text(&format!("applied.{key}")).map(str::to_owned);
    // Before the first pass has recorded anything, the dialog's opening values are not edits.
    was("series")?;
    if was("series") != Some(now("series")) || was("point") != Some(now("point")) {
        return None;
    }
    let fill = if was("hex") != Some(now("hex")) {
        json!(hex_fill(&now("hex"))?)
    } else if was("fill") != Some(now("fill")) {
        match now("fill").as_str() {
            "" | "auto" => Value::Null,
            slot => json!(slot),
        }
    } else {
        return None;
    };
    let mut p = json!({"id": id, "series": now("series").parse::<u64>().unwrap_or(0), "fill": fill});
    if let Ok(point) = now("point").parse::<u64>() {
        p["point"] = json!(point);
    }
    Some(p)
}

/// Applies a changed fill (or a newly complete hex colour) to the chosen series at once, and
/// records the values it has seen. A new series or data point clears the hex box, so the next
/// colour is typed into an empty box rather than after the last one.
pub(crate) fn each_pass(app: &mut crate::SlideApp, _ctx: &egui::Context, dialog: &mut HostedParamDialog) {
    let fields = dialog.fields().clone();
    if fields.int("id").is_none() {
        return;
    }
    let moved = TRACKED[..2].iter().any(|key| fields.text(&format!("applied.{key}")).is_some_and(|was| Some(was) != fields.text(key)));
    if moved && !fields.text("hex").unwrap_or_default().is_empty() {
        dialog.set_field("hex", FieldValue::Text(String::new()));
    }
    if let Some(p) = pending_format(&fields)
        && let Err(e) = app.run("chart.format", p)
    {
        app.set_status(e);
    }
    let fields = dialog.fields().clone();
    for key in TRACKED {
        let now = fields.text(key).unwrap_or_default().to_owned();
        // A half-typed hex colour is not recorded, so the pass that completes it still differs.
        if key == "hex" && !now.is_empty() && hex_fill(&now).is_none() {
            continue;
        }
        if fields.text(&format!("applied.{key}")) != Some(now.as_str()) {
            dialog.set_field(format!("applied.{key}"), FieldValue::Text(now));
        }
    }
}

/// Close applies only an edit no pass has applied yet (one made and closed in the same pass, as
/// `ui.dialog.set` then `ui.dialog.confirm` can); the rest applied as it was made.
pub(crate) fn finish(app: &mut crate::SlideApp, result: &ParamResult, _host: &mut DialogHost) -> Result<(), String> {
    match pending_format(&result.fields) {
        Some(p) => app.run("chart.format", p).map(|_| ()),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use deckcraft_model::chart::Chart;
    use deckcraft_model::style::ColorBase;
    use deckcraft_model::{Fill, ShapeKind};
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable as _;
    use serde_json::json;

    use crate::{Services, SlideApp};

    fn chart(h: &Harness<'_, SlideApp>) -> Chart {
        let st = h.state().session.active().unwrap();
        st.doc.slides[st.selection.slide]
            .shapes
            .iter()
            .find_map(|s| if let ShapeKind::Chart(c) = &s.kind { Some((**c).clone()) } else { None })
            .unwrap()
    }

    fn is_bfbfbf(fill: Option<&Fill>) -> bool {
        matches!(fill, Some(Fill::Solid { color }) if color.base == ColorBase::Rgb { rgb: deckcraft_color::Rgba::rgb(0xBF, 0xBF, 0xBF) })
    }

    fn set(h: &mut Harness<'_, SlideApp>, field: &str, value: &str) {
        let ctx = h.ctx.clone();
        crate::dialogs::control(h.state_mut(), &ctx, "ui.dialog.set", &json!({"dialog": "top", "field": field, "value": value})).unwrap().unwrap();
        h.run_steps(3);
    }

    /// The footer's Close (the accept button), below the title bar's close button.
    fn close_button<'h>(h: &'h Harness<'_, SlideApp>) -> egui_kittest::Node<'h> {
        h.query_all_by_label("Close").max_by(|a, b| a.rect().center().y.total_cmp(&b.rect().center().y)).expect("the accept button is labelled Close")
    }

    fn type_hex(h: &mut Harness<'_, SlideApp>) {
        h.get_by_label("More Colors… #").click();
        h.run_steps(2);
        h.get_by_label("More Colors… #").type_text("BFBFBF");
        h.run_steps(1);
        h.key_press(egui::Key::Enter);
        h.run_steps(3);
    }

    /// QA ppt-l7-chart-message: pick the series「メール」, type BFBFBF under Fill › More Colors… # and
    /// press Enter, switch to「電話」, type BFBFBF again, then Close: both series end up BFBFBF.
    /// Enter keeps the dialog open and switching series recolours nothing by itself.
    #[test]
    fn more_colors_hex_colours_two_series_in_one_visit() {
        let mut session = deckcraft_engine::Session::with_new();
        session.execute("slide.new", &json!({"layout": "blank"})).unwrap();
        let id = session.execute("insert.chart", &json!({})).unwrap()["id"].as_u64().unwrap();
        session
            .execute(
                "chart.data",
                &json!({"id": id, "categories": ["4月", "5月"], "series": [
                    {"name": "店頭", "values": [1, 2]}, {"name": "メール", "values": [3, 4]}, {"name": "電話", "values": [5, 6]}
                ]}),
            )
            .unwrap();
        session.execute("edit.select", &json!({"ids": [id]})).unwrap();
        let mut h = crate::test_harness::harness_with(
            session,
            Services::default(),
            Harness::<SlideApp>::builder().with_size(egui::vec2(1440.0, 900.0)).with_step_dt(1.0 / 60.0),
            |_| {},
        );
        h.run_steps(2);
        h.state_mut().open_dialog("chartFormat", json!({}));
        h.run_steps(3);
        let _ = close_button(&h);
        set(&mut h, "series", "1");
        assert_eq!(chart(&h).series[1].fill, None, "choosing a series colours nothing");
        type_hex(&mut h);
        assert!(crate::dialogs::modal_open(&h.ctx), "Enter keeps the dialog open");
        assert!(is_bfbfbf(chart(&h).series[1].fill.as_ref()), "{:?}", chart(&h).series[1].fill);
        let before = chart(&h).series[2].fill.clone();
        set(&mut h, "series", "2");
        assert_eq!(chart(&h).series[2].fill, before, "switching series recolours nothing");
        assert!(is_bfbfbf(chart(&h).series[1].fill.as_ref()));
        type_hex(&mut h);
        close_button(&h).click();
        h.run_steps(3);
        assert!(!crate::dialogs::modal_open(&h.ctx));
        let c = chart(&h);
        assert!(is_bfbfbf(c.series[1].fill.as_ref()) && is_bfbfbf(c.series[2].fill.as_ref()), "{:?}", c.series);
        assert!(!is_bfbfbf(c.series[0].fill.as_ref()));
    }
}
