use craft::ui::contract::Bind;
use craft::ui::patterns::form_dialogs::{DialogFields, HostedParamDialog, Param, ParamDialog, ParamKind, ParamLayout, ParamResult, ParamTab};
use craft::ui::runtime::env::Word;
use craft::ui::sections::{DialogRole, FooterButton};
use serde_json::json;

/// The Notes and Handouts tab's index.
const NOTES_TAB: usize = 1;

/// Opens Header and Footer with dependent rows nested under their check boxes: the Slide tab, and
/// Notes and Handouts (the notes master's date, header, page number and footer), as in PowerPoint.
pub(crate) fn open(app: &crate::SlideApp, ctx: &egui::Context, params: &serde_json::Value) -> HostedParamDialog {
    let tab = if params.get("tab").and_then(serde_json::Value::as_str) == Some("notes") { NOTES_TAB } else { 0 };
    let hf = app.session.active().map(|st| st.doc.header_footer.clone()).unwrap_or_default();
    let master = app.session.active().and_then(|s| s.doc.notes_master.clone());
    let has = |k: deckcraft_model::PhType| master.as_ref().is_some_and(|m| m.shapes.iter().any(|x| x.ph_type() == Some(k)));
    let text_of = |k: deckcraft_model::PhType| {
        master
            .as_ref()
            .and_then(|m| m.shapes.iter().find(|x| x.ph_type() == Some(k)))
            .and_then(|x| x.text.as_ref())
            .map(|t| t.text())
            .unwrap_or_default()
    };
    let notes = (
        has(deckcraft_model::PhType::Date),
        has(deckcraft_model::PhType::Header),
        text_of(deckcraft_model::PhType::Header),
        has(deckcraft_model::PhType::SlideNum),
        has(deckcraft_model::PhType::Footer),
        text_of(deckcraft_model::PhType::Footer),
    );
    let fmt_now = if hf.date_format.is_empty() { "datetime1".to_owned() } else { hf.date_format.clone() };
    let formats: Vec<(String, craft::ui::runtime::env::Label)> =
        super::date_time::date_rows("en-US").into_iter().map(|(id, label)| (id.to_owned(), label.into())).collect();
    // The rows are built on each pass, so their translated labels follow a language switch. #1488's catalog rows
    // for the nested captions keep its two-space indent; the form indents them itself, so the spaces are trimmed.
    HostedParamDialog::new(ctx, "headerFooter", DialogFields::new(), move |fields| {
        let slide_rows = vec![
            Param::new("date", Word::plain(tl!("Date and time")), ParamKind::bool(hf.date)),
            Param::new(
                "dateText",
                Word::plain(tl!("  Fixed date (empty = update automatically):").trim_start()),
                ParamKind::text(hf.date_text.clone()),
            )
            .under_row("date"),
            Param::new("dateFormat", Word::plain(tl!("Format:")), ParamKind::choice(formats.clone(), Some(fmt_now.clone())))
                .under_row("date")
                .enabled_when("date", true)
                .enabled_when("dateText", ""),
            Param::new("num", Word::plain(tl!("Slide number")), ParamKind::bool(hf.slide_number)),
            Param::new("footer", Word::plain(tl!("Footer")), ParamKind::bool(hf.footer)),
            Param::new("footerText", Word::plain(tl!("  Footer text:").trim_start()), ParamKind::text(hf.footer_text.clone())).under_row("footer"),
            Param::new("hide", Word::plain(tl!("Don't show on title slide")), ParamKind::bool(hf.hide_on_title)),
        ];
        let (n_date, n_header, n_header_text, n_page, n_footer, n_footer_text) = notes.clone();
        let notes_rows = vec![
            Param::new("n_date", Word::plain(tl!("Date and time")), ParamKind::bool(n_date)),
            Param::new("n_dateText", Word::plain(tl!("  Fixed date (empty = update automatically):").trim_start()), ParamKind::text(""))
                .under_row("n_date"),
            Param::new("n_header", Word::plain(tl!("Header")), ParamKind::bool(n_header)),
            Param::new("n_headerText", Word::plain(tl!("  Header text:").trim_start()), ParamKind::text(n_header_text)).under_row("n_header"),
            Param::new("n_page", Word::plain(tl!("Page number")), ParamKind::bool(n_page)),
            Param::new("n_footer", Word::plain(tl!("Footer")), ParamKind::bool(n_footer)),
            Param::new("n_footerText", Word::plain(tl!("  Footer text:").trim_start()), ParamKind::text(n_footer_text)).under_row("n_footer"),
        ];
        let tabs = vec![ParamTab::new(tl!("Slide"), slide_rows), ParamTab::new(tl!("Notes and Handouts"), notes_rows)];
        let hidden = vec![Param::new("shownFormat", "", ParamKind::text(fmt_now.clone())).shown(false)];
        ParamDialog::new("headerFooter", Word::plain(tl!("Header and Footer")), hidden)
            .tabs(tabs)
            .layout(ParamLayout::Document)
            .caption_column(true)
            .ok_label(Word::plain(tl!("Apply to All")).into())
            .extra_buttons(vec![("apply".to_owned(), FooterButton::new(Word::plain(tl!("Apply")), DialogRole::Alternative))])
            .values(Bind::bound(fields))
    })
    .tab(tab)
}

/// Applies the selected scope without rewriting imported date formats left untouched.
pub(crate) fn finish(app: &mut crate::SlideApp, result: &ParamResult, _host: &mut craft::ui::dialog::DialogHost) -> Result<(), String> {
    let fields = &result.fields;
    if result.tab == NOTES_TAB {
        let params = json!({
            "date": fields.bool("n_date"), "dateText": fields.text("n_dateText"), "header": fields.bool("n_header"),
            "headerText": fields.text("n_headerText"), "footer": fields.bool("n_footer"), "footerText": fields.text("n_footerText"),
            "pageNumber": fields.bool("n_page"),
        });
        return app.run("design.notesHeaderFooter", params).map(|_| ());
    }
    let mut params = json!({
        "date": fields.bool("date"), "dateText": fields.text("dateText"), "slideNumber": fields.bool("num"),
        "footer": fields.bool("footer"), "footerText": fields.text("footerText"), "hideOnTitle": fields.bool("hide"),
        "all": result.button.is_none(),
    });
    if fields.text("dateFormat") != fields.text("shownFormat") {
        params["dateFormat"] = json!(fields.text("dateFormat"));
    }
    app.run("design.headerFooter", params).map(|_| ())
}
