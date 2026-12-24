//! Home ▸ New Slide ▸ Slides from Outline: a file's outline becomes slides.
//! Picture Format ▸ Picture Effects.

use deckcraft_engine::Session;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;

use crate::{Services, SlideApp};

/// A 4×4 picture.
const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAQAAAAECAIAAAAmkwkpAAAAEElEQVR4nGNwaDgARwzEcQBoUhgBbi01fQAAAABJRU5ErkJggg==";

fn harness(app: SlideApp) -> Harness<'static, SlideApp> {
    let mut h = Harness::builder().with_size(egui::vec2(1800.0, 900.0)).build_ui_state(
        |ui, app: &mut SlideApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        app,
    );
    h.run_steps(3);
    h
}

#[test]
fn outline_dialog_makes_slides_from_the_picked_file() {
    let services = Services {
        pick_open: Some(Box::new(|purpose: &str| (purpose == "outline").then(|| "plan.txt".to_string()))),
        read: Some(Box::new(|_: &str| Ok("First\n\tpoint\nSecond\n".as_bytes().to_vec()))),
        ..Default::default()
    };
    let mut app = SlideApp::new(Session::with_new(), services);
    app.run("app.dialog", json!({"id": "outline"})).unwrap();
    let mut h = harness(app);
    let before = h.state().session.active().unwrap().doc.slides.len();
    h.get_by_label("Insert from File…").click();
    h.run_steps(3);
    assert!(h.state().dialog.is_none(), "the dialog closes");
    let doc = &h.state().session.active().unwrap().doc;
    let titles: Vec<String> = doc.slides.iter().skip(1).map(|s| s.title()).collect();
    assert_eq!(doc.slides.len(), before + 2);
    assert_eq!(titles, ["First", "Second"]);
}

#[test]
fn picture_effects_menu_sets_a_bevel_on_the_picture() {
    let mut session = Session::with_new();
    session.execute("insert.picture", &json!({"name": "a.png", "data": PNG})).unwrap();
    let mut app = SlideApp::new(session, Services::default());
    app.ui.tab = "Picture Format".into();
    let mut h = harness(app);
    h.get_by_label("Picture Effects").click();
    h.run_steps(2);
    h.get_by_label_contains("Bevel").click();
    h.run_steps(2);
    h.get_by_label("circle").click();
    h.run_steps(2);
    let shape = h.state().session.active().unwrap().selected_shapes()[0].clone();
    let effects = format!("{:?}", shape.effects);
    assert!(effects.contains("bevelT") && effects.contains("circle"), "{effects}");
}
