use crate::SlideApp;
use craft::ui::contract::{CollectionEvent, ShowCollection as _, WordSetCx as _};
use craft::ui::dialog::{DialogHost, DialogId, DialogResult, DialogStack, StackDialog, dialog_id};
use craft::ui::list::{Finding, Findings, FindingsList, FindingsWords, Severity};
use craft::ui::patterns::form_dialogs::{FormButtons, FormDialog};
use egui::{Context, Ui};
use serde_json::{Value, json};

/// Accessibility findings and the document locations their activations reveal.
struct AccessibilityDialog {
    findings: Vec<Finding>,
    targets: Vec<(u64, Option<u64>)>,
    go_to: Option<usize>,
}

impl AccessibilityDialog {
    fn set_findings(&mut self, findings: Vec<Finding>, targets: Vec<(u64, Option<u64>)>) {
        self.findings = findings;
        self.targets = targets;
    }

    fn take_go_to(&mut self) -> Option<(u64, Option<u64>)> {
        self.go_to.take().and_then(|at| self.targets.get(at).copied())
    }
}

impl StackDialog for AccessibilityDialog {
    type Result = ();

    fn id(&self) -> DialogId {
        dialog_id("accessibility")
    }

    fn key(&self) -> Option<&str> {
        Some("accessibility")
    }

    fn show(&mut self, ui: &mut Ui, _: &DialogStack) -> Option<DialogResult<()>> {
        let shown = FormDialog::<bool>::own(tl!("Accessibility Checker")).buttons(FormButtons::Close).show(ui, |ui, _, _| {
            let source = Findings::new(&self.findings);
            let events = FindingsList::new("Accessibility issues")
                .empty(tl!("No accessibility issues found. People with disabilities should not have difficulty reading this document."))
                .max_rows(12)
                .show_items(ui, &source, &mut |key, icx| self.findings[*key as usize].row(&icx.words::<FindingsWords>()))
                .events;
            for event in events {
                if let CollectionEvent::Activate(id) = event {
                    self.go_to = Some(id as usize);
                }
            }
            true
        });
        shown.closed.map(|_| DialogResult::Ok(()))
    }
}

/// One finding as shown, in the interface language: the issue is looked up on its own (a whole
/// line with the slide number and shape name in it has no catalog row, so it stayed English), then
/// the contrast ratio the engine returns in its own field and the shape's name.
fn finding_line(item: &Value) -> String {
    let slide = item.get("slide").and_then(Value::as_u64).unwrap_or(0).saturating_add(1);
    let mut issue = crate::i18n::t(item.get("issue").and_then(Value::as_str).unwrap_or("")).to_string();
    if let Some(ratio) = item.get("contrast").and_then(Value::as_f64) {
        issue.push_str(&format!(" ({ratio:.1}:1)"));
    }
    if let Some(name) = item.get("name").and_then(Value::as_str) {
        issue.push_str(&format!(" — {name}"));
    }
    crate::i18n::fmt(tl!("Slide {n}: {issue}"), &[("n", &slide.to_string()), ("issue", &issue)])
}

fn findings(app: &mut SlideApp) -> (Vec<Finding>, Vec<(u64, Option<u64>)>) {
    let result = app.session.execute("review.accessibility", &json!({})).unwrap_or_default();
    let mut findings = Vec::new();
    let mut targets = Vec::new();
    for item in result.as_array().into_iter().flatten() {
        let slide = item.get("slide").and_then(Value::as_u64).unwrap_or(0);
        // The row id and its target share one ordering.
        findings.push(Finding::new(targets.len() as u64, Severity::Warning, finding_line(item)));
        targets.push((slide, item.get("shape").and_then(Value::as_u64)));
    }
    (findings, targets)
}

/// Opens the checker with the active presentation's findings.
pub(crate) fn open(app: &mut SlideApp, _ctx: &Context, host: &mut DialogHost, _params: &Value) -> Result<Option<DialogId>, String> {
    let (findings, targets) = findings(app);
    Ok(Some(host.open(AccessibilityDialog { findings, targets, go_to: None })))
}

/// Reveals activated findings and refreshes the checker while it is open.
pub(crate) fn pump(app: &mut SlideApp, _ctx: &Context, host: &mut DialogHost) {
    let _ = host.take::<AccessibilityDialog>();
    let Some(dialog) = host.get_mut::<AccessibilityDialog>() else { return };
    // FindingsList emits Activate from this pass's input; taking it prevents replay in another pass.
    // Resolve against the shown targets before a refresh can reorder the rows.
    if let Some((slide, shape)) = dialog.take_go_to() {
        let _ = app.run("slide.go", json!({"index": slide}));
        if let Some(shape) = shape {
            let _ = app.run("edit.select", json!({"ids": [shape]}));
        }
    }
    let (findings, targets) = findings(app);
    if dialog.findings != findings || dialog.targets != targets {
        dialog.set_findings(findings, targets);
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    /// QA: the Accessibility Checker's findings read in Japanese in the Japanese interface.
    #[test]
    fn findings_are_translated() {
        crate::i18n::set_current(crate::i18n::Lang::from_code("ja").unwrap());
        let alt = super::finding_line(&json!({"slide": 1, "shape": 3, "name": "Picture 2", "issue": "Missing alternative text"}));
        let contrast = super::finding_line(&json!({"slide": 0, "issue": "Hard-to-read text contrast", "contrast": 2.04}));
        let title = super::finding_line(&json!({"slide": 2, "issue": "Missing slide title"}));
        crate::i18n::set_current(crate::i18n::Lang::EN);
        assert_eq!(alt, "スライド 2: 代替テキストがありません — Picture 2");
        assert_eq!(contrast, "スライド 1: 読みにくい文字のコントラスト (2.0:1)");
        assert_eq!(title, "スライド 3: スライド タイトルがありません");
        assert_eq!(super::finding_line(&json!({"slide": 0, "issue": "Missing slide title"})), "Slide 1: Missing slide title");
    }
}
