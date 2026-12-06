//! The password to modify: Save As › Tools › General Options sets it, and opening a presentation
//! that has one asks for it (or Read Only).

use craft::i18n::Word;
use craft::ui::contract::Bind;
use craft::ui::patterns::form_dialogs::{DialogFields, FieldValue, Param, ParamDialog, ParamLayout};
use craft::ui::sections::{DialogRole, FooterButton};

/// A password row: the text is hidden as it is typed and never remembered between openings.
fn password_row(key: &'static str, label: &'static str) -> Param {
    Param::custom(key, Word::plain(crate::i18n::t(label)), move |ui, fields, _| {
        let mut text = fields.text(key).unwrap_or_default().to_owned();
        let response = ui.add(egui::TextEdit::singleline(&mut text).password(true).desired_width(180.0));
        if response.changed() {
            fields.set(key, FieldValue::Text(text));
        }
        response
    })
    .opens_with(FieldValue::Text(String::new()))
    .not_remembered()
}

fn text_of<'a>(fields: &'a DialogFields, key: &str) -> &'a str {
    fields.text(key).unwrap_or_default()
}

/// Save As › Tools › General Options: the password to modify, typed twice.
pub(crate) mod general_options {
    use super::{Bind, DialogFields, Param, ParamDialog, ParamLayout, Word, password_row, text_of};
    use craft::ui::dialog::DialogHost;
    use craft::ui::patterns::form_dialogs::{HostedParamDialog, ParamResult};
    use serde_json::json;

    pub(crate) fn open(_app: &crate::SlideApp, ctx: &egui::Context, _params: &serde_json::Value) -> HostedParamDialog {
        // The rows are built on each pass, so their translated labels follow a language switch.
        HostedParamDialog::new(ctx, "generalOptions", DialogFields::new(), |fields| {
            let rows = vec![
                Param::section(Word::plain(tl!("File sharing options for this document"))),
                password_row("pw", "Password to modify:"),
                password_row("pw2", "Reenter password to modify:"),
            ];
            ParamDialog::new("generalOptions", Word::plain(tl!("General Options")), rows)
                .layout(ParamLayout::Document)
                .caption_column(true)
                .values(Bind::bound(fields))
        })
    }

    /// Sets (or, when empty, removes) the password; a mismatch keeps the dialog open with the reason.
    pub(crate) fn finish(app: &mut crate::SlideApp, result: &ParamResult, _host: &mut DialogHost) -> Result<(), String> {
        let (pw, pw2) = (text_of(&result.fields, "pw"), text_of(&result.fields, "pw2"));
        if pw != pw2 {
            return Err(tl!("The passwords do not match.").to_owned());
        }
        app.session.execute("file.setModifyPassword", &json!({"password": pw})).map_err(|e| crate::i18n::t(&e.to_string()).to_owned())?;
        app.set_status(if pw.is_empty() { "The password to modify was removed." } else { "Set a password to modify. Save to keep it." });
        Ok(())
    }
}

/// Opening a presentation that has a password to modify: the password, or Read Only, or Cancel
/// (which closes it again; see `dialogs::settle`).
pub(crate) mod unlock {
    use super::{Bind, DialogFields, DialogRole, FooterButton, Param, ParamDialog, ParamLayout, Word, password_row, text_of};
    use craft::ui::dialog::DialogHost;
    use craft::ui::patterns::form_dialogs::{HostedParamDialog, ParamResult};
    use serde_json::json;

    /// Whether the active presentation still waits for its password to modify.
    pub(crate) fn still_locked(app: &crate::SlideApp) -> bool {
        app.session.active().is_some_and(|d| d.lock == Some(deckcraft_engine::DocLock::Password))
    }

    pub(crate) fn open(app: &crate::SlideApp, ctx: &egui::Context, _params: &serde_json::Value) -> HostedParamDialog {
        let name = app.session.active().map(|s| s.title()).unwrap_or_default();
        // The rows are built on each pass, so their translated labels follow a language switch.
        HostedParamDialog::new(ctx, "unlockPassword", DialogFields::new(), move |fields| {
            let message = crate::i18n::fmt(tl!("“{name}” is protected. Enter the password to modify, or open it read-only."), &[("name", &name)]);
            let rows = vec![Param::read_only_text("message", "", message).full_width(), password_row("pw", "Password:")];
            ParamDialog::new("unlockPassword", Word::plain(tl!("Password")), rows)
                .layout(ParamLayout::Document)
                .caption_column(true)
                .extra_buttons(vec![("readOnly".to_owned(), FooterButton::new(Word::plain(tl!("Read Only")), DialogRole::Alternative))])
                .values(Bind::bound(fields))
        })
    }

    /// OK tries the password (a wrong one keeps the dialog open); Read Only opens it without one.
    pub(crate) fn finish(app: &mut crate::SlideApp, result: &ParamResult, _host: &mut DialogHost) -> Result<(), String> {
        if result.button.as_deref() == Some("readOnly") {
            return app.run("file.unlock", json!({"readOnly": true})).map(|_| ());
        }
        app.session
            .execute("file.unlock", &json!({"password": text_of(&result.fields, "pw")}))
            .map(|_| ())
            .map_err(|e| crate::i18n::t(&e.to_string()).to_owned())
    }
}
