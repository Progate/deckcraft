//! PowerPoint コースの QA で見つかった不具合の回帰テスト（狭いリボンの［トリミング］、ノートの欄への貼り付け）

#![allow(clippy::unwrap_used, clippy::expect_used)]

use deckcraft_engine::Session;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;

use crate::{Services, SlideApp};

fn png() -> Vec<u8> {
    // 1×1 RGB PNG
    const HEX: &str =
        "89504e470d0a1a0a0000000d4948445200000001000000010802000000907753de0000000c49444154789c63f8cfc0000003010100c9fe92ef0000000049454e44ae426082";
    (0..HEX.len()).step_by(2).map(|i| u8::from_str_radix(&HEX[i..i + 2], 16).expect("hex")).collect()
}

fn harness(app: SlideApp, width: f32) -> Harness<'static, SlideApp> {
    let mut h = Harness::builder().with_size(egui::vec2(width, 900.0)).build_ui_state(
        |ui, app: &mut SlideApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        app,
    );
    h.run_steps(4);
    h
}

/// 写真を選び［図の形式］タブを開いたアプリ
fn picture_app() -> SlideApp {
    let mut s = Session::with_new();
    s.execute("insert.picture", &json!({"name": "photo.png", "data": deckcraft_engine::cmd::base64_encode(&png())})).unwrap();
    let mut app = SlideApp::new(s, Services::default());
    app.ui.tab = "Picture Format".into();
    app
}

/// QA ppt-l8-crop：演習の画面くらいの幅でも、［トリミング］と［サイズ］は窓の中に残る。図のスタイルのギャラリーが
/// 先に縮み、さらに狭いと 1 つのボタンに畳まれる
#[test]
fn crop_stays_on_a_narrow_picture_format_ribbon() {
    for width in [1440.0, 1100.0] {
        let h = harness(picture_app(), width);
        let crop = h.get_by_label("Crop").rect();
        assert!(crop.max.x <= width - 8.0, "Crop at {crop:?} is outside a {width} wide window");
    }
    // とても狭いときは、図のスタイルは［クイック スタイル］のボタンになる
    let h = harness(picture_app(), 1100.0);
    assert!(h.query_by_label("Quick Styles").is_some(), "the gallery folds into one button");
    // 少し広ければ、入るだけ並べて残りは［その他］から開く
    let h = harness(picture_app(), 1800.0);
    assert!(h.query_by_label("More").is_some() && h.query_by_label("Quick Styles").is_none());
    // 広ければ全部並ぶ（畳むボタンも［その他］も無い）
    let h = harness(picture_app(), 3600.0);
    assert!(h.query_by_label("Quick Styles").is_none() && h.query_by_label("More").is_none());
}

/// QA ppt-l13-notes：スライドの文字を切り取り、ノートの欄の空いたところ（2 行目より下）をクリックして貼り付けると、
/// ノートに入る（スライドの文字には貼られない）
#[test]
fn cut_text_pastes_into_the_notes_pane_clicked_anywhere() {
    let mut s = Session::with_new();
    let id = s.execute("insert.textBox", &json!({"text": "Opening remarks"})).unwrap()["id"].as_u64().unwrap();
    s.execute("edit.select", &json!({"ids": [id]})).unwrap();
    s.execute("text.edit", &json!({})).ok();
    let mut app = SlideApp::new(s, Services::default());
    app.ui.notes = true;
    app.ui.notes_height = 220.0;
    let mut h = harness(app, 1400.0);
    // スライドの文字を全部選んで切り取る
    h.state_mut().session.execute("edit.select", &json!({"ids": [id]})).unwrap();
    h.event(egui::Event::Cut);
    h.run_steps(2);
    let slide_text = |h: &Harness<'_, SlideApp>| {
        let st = h.state().session.active().unwrap();
        st.current_slide().unwrap().shapes.iter().filter_map(|sh| sh.text.as_ref().map(|t| t.text())).collect::<Vec<_>>().join("|")
    };
    let after_cut = slide_text(&h);
    // ノートの欄の下のほう（状態欄のすぐ上）をクリックする
    let pos = egui::pos2(700.0, 900.0 - 28.0 - 24.0);
    h.event(egui::Event::PointerMoved(pos));
    h.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE });
    h.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE });
    h.run_steps(3);
    assert!(h.ctx.memory(|m| m.has_focus(egui::Id::new("notes_edit"))), "a click low in the notes pane focuses the notes");
    h.event(egui::Event::Paste("Opening remarks".into()));
    h.run_steps(2);
    assert_eq!(h.state().notes_buf.2.text, "Opening remarks", "pasted into the notes");
    assert_eq!(slide_text(&h), after_cut, "nothing pasted on the slide");
}
