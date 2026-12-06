//! File › Info › Check for Issues › Inspect Document: choose what to look for, Inspect, then
//! Remove All per category that has something (`file.inspect`, `file.inspectRemove`).

use craft::i18n::Word;
use craft::ui::contract::Bind;
use craft::ui::dialog::DialogHost;
use craft::ui::patterns::form_dialogs::{DialogFields, FieldValue, HostedParamDialog, Param, ParamDialog, ParamKind, ParamLayout, ParamResult};
use serde_json::{Value, json};

/// The categories Inspect Document checks: (`file.inspectRemove` kind, title, what it looks for).
const INSPECT_ROWS: [(&str, &str, &str); 5] = [
    ("comments", "Comments", "Inspects the presentation for comments."),
    (
        "properties",
        "Document Properties and Personal Information",
        "Inspects for hidden metadata or personal information saved with the presentation.",
    ),
    ("hiddenSlides", "Hidden Slides", "Inspects the presentation for slides that are hidden in the slide show."),
    ("offSlide", "Off-Slide Content", "Inspects the presentation for objects that are not visible because they are outside the slide area."),
    ("notes", "Presentation Notes", "Inspects the presentation for information in the presenter's notes."),
];

/// The result line of one category after Inspect.
fn result_text(fields: &DialogFields, kind: &str) -> String {
    let n = fields.int(&format!("count.{kind}")).unwrap_or(0);
    if fields.bool(&format!("on.{kind}")) == Some(false) {
        tl!("Not inspected.").to_owned()
    } else if fields.bool(&format!("removed.{kind}")) == Some(true) {
        tl!("All items were removed.").to_owned()
    } else if n == 0 {
        tl!("No items were found.").to_owned()
    } else {
        crate::i18n::fmt(tl!("Items were found: {n}"), &[("n", &n.to_string())])
    }
}

pub(crate) fn open(_app: &crate::SlideApp, ctx: &egui::Context, _params: &Value) -> HostedParamDialog {
    let fields = DialogFields::from_pairs([("inspected", FieldValue::Bool(false))]);
    // The rows are built on each pass, so their translated labels follow a language switch.
    HostedParamDialog::new(ctx, "inspect", fields, |fields| {
        let mut rows = vec![
            Param::new("inspected", "", ParamKind::bool(false)).shown(false).not_remembered(),
            Param::read_only_text("intro", "", Word::plain(tl!("To check the document for the selected content, click Inspect.")))
                .full_width()
                .visible_when("inspected", false),
        ];
        for (kind, label, detail) in INSPECT_ROWS {
            rows.push(
                Param::new(format!("on.{kind}"), Word::plain(tl!(label)), ParamKind::bool(true))
                    .tooltip(tl!(detail))
                    .visible_when("inspected", false),
            );
            rows.push(
                Param::custom(format!("result.{kind}"), Word::plain(tl!(label)), move |ui, fields, context| {
                    ui.horizontal(|ui| {
                        ui.label(result_text(fields, kind));
                        let found = fields.int(&format!("count.{kind}")).unwrap_or(0) > 0;
                        let removed = fields.bool(&format!("removed.{kind}")) == Some(true);
                        let checked = fields.bool(&format!("on.{kind}")) != Some(false);
                        if checked && found && !removed && ui.button(tl!("Remove All")).clicked() {
                            context.request_action(format!("remove.{kind}"));
                        }
                    })
                    .response
                })
                .visible_when("inspected", true)
                .not_remembered(),
            );
        }
        rows.push(
            Param::custom("inspectButton", "", |ui, fields, context| {
                let label = if fields.bool("inspected") == Some(true) { tl!("Reinspect") } else { tl!("Inspect") };
                let response = ui.button(label);
                if response.clicked() {
                    context.request_action("inspect");
                }
                response
            })
            .not_remembered(),
        );
        ParamDialog::new("inspect", Word::plain(tl!("Document Inspector")), rows)
            .values(Bind::bound(fields))
            .layout(ParamLayout::Document)
            .caption_column(true)
            .ok_label(Word::plain(tl!("Close")).into())
    })
}

/// Runs Inspect and Remove All as their buttons ask, keeping the counts in the dialog's fields.
pub(crate) fn each_pass(app: &mut crate::SlideApp, _ctx: &egui::Context, dialog: &mut HostedParamDialog) {
    for action in dialog.take_actions() {
        if action == "inspect" {
            dialog.set_field("inspected", FieldValue::Bool(true));
            for (kind, _, _) in INSPECT_ROWS {
                dialog.set_field(format!("removed.{kind}"), FieldValue::Bool(false));
            }
        } else if let Some(kind) = action.strip_prefix("remove.") {
            match app.run("file.inspectRemove", json!({"kind": kind})) {
                Ok(_) => dialog.set_field(format!("removed.{kind}"), FieldValue::Bool(true)),
                Err(e) => app.set_status(e),
            }
        }
    }
    if dialog.fields().bool("inspected") != Some(true) {
        return;
    }
    let found = app.session.execute("file.inspect", &json!({})).unwrap_or_default();
    for (kind, _, _) in INSPECT_ROWS {
        let n = match &found[kind] {
            Value::Array(a) => a.len() as u64,
            v => v.as_u64().unwrap_or(0),
        };
        let key = format!("count.{kind}");
        if dialog.fields().int(&key) != Some(n as i64) {
            dialog.set_field(key, FieldValue::Int(n as i64));
        }
    }
}

/// Close does nothing more: Remove All acted when it was pressed.
pub(crate) fn finish(_app: &mut crate::SlideApp, _result: &ParamResult, _host: &mut DialogHost) -> Result<(), String> {
    Ok(())
}
