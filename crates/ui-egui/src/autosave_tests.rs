//! 自動保存（`autosave.rs`）の要件ごとのテスト。時刻は `autosave_tick` に秒で渡す。

#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use deckcraft_engine::Session;
use serde_json::json;

/// テストごとのファイルの置き場所
fn dir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("deckcraft-autosave-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// `slides` 枚のプレゼンテーションを `path` に保存する（拡張子が形式を決める）
fn deck(path: &std::path::Path, slides: usize) -> String {
    let mut s = Session::with_new();
    for _ in 1..slides {
        s.execute("slide.new", &json!({})).unwrap();
    }
    let path = path.to_string_lossy().to_string();
    s.execute("file.saveAs", &json!({"path": path})).unwrap();
    path
}

/// `path` にあるプレゼンテーションのスライドの枚数
fn slides_on_disk(path: &str) -> usize {
    let bytes = std::fs::read(path).unwrap();
    deckcraft_engine::cmd::file::open_presentation(path, &bytes).unwrap().slides.len()
}

/// パッケージの主な部分の種類（`presentation`・`template`・`slideshow`）
fn package_kind(path: &str) -> String {
    let bytes = std::fs::read(path).unwrap();
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let ct = std::io::read_to_string(z.by_name("[Content_Types].xml").unwrap()).unwrap();
    ["presentation", "template", "slideshow"].into_iter().find(|k| ct.contains(&format!("presentationml.{k}.main+xml"))).unwrap().to_string()
}

/// 起こしたときに `path` を受け取ったアプリ
fn app_with(path: &str) -> SlideApp {
    let mut app = SlideApp::new(Session::new(), crate::Services::default());
    assert!(app.open_from_system(&[path.to_string()]).is_empty());
    app
}

/// 自動保存の時計を `t` 秒まで進め、書いている途中の保存を書き終えるまで待つ
fn settle(app: &mut SlideApp, t: f64) {
    app.autosave_tick(t);
    app.poll_autosave(true).unwrap();
}

fn add_slide(app: &mut SlideApp) {
    app.run("slide.new", json!({})).unwrap();
}

#[test]
fn r10_autosave_is_on_by_default_and_writes_once_editing_stops() {
    let d = dir("default");
    let path = deck(&d.join("Deck.pptx"), 1);
    let mut app = app_with(&path);
    assert!(app.autosave_on());
    app.autosave_tick(0.0);
    add_slide(&mut app);
    settle(&mut app, 1.0);
    assert_eq!(slides_on_disk(&path), 1, "written only after editing has stopped for a moment");
    settle(&mut app, 1.0 + QUIET_SECS);
    assert_eq!(slides_on_disk(&path), 2);
    assert!(!app.session.active().unwrap().is_dirty());
}

#[test]
fn r10_the_learners_choice_wins_over_the_default_and_ctrl_s_still_saves() {
    let d = dir("choice");
    let path = deck(&d.join("Deck.pptx"), 1);
    let mut app = app_with(&path);
    app.run("app.autosave", json!({"on": false})).unwrap();
    app.set_autosave_default(true);
    assert!(!app.autosave_on(), "the switch the learner turned off stays off");
    let saved: crate::UiState = serde_json::from_value(serde_json::to_value(&app.ui).unwrap()).unwrap();
    assert_eq!(saved.autosave, Some(false), "kept in ui.json");
    add_slide(&mut app);
    settle(&mut app, 0.0);
    settle(&mut app, 60.0);
    assert_eq!(slides_on_disk(&path), 1);
    assert_eq!(app.flush_autosave(), Ok(()), "off: nothing to write");
    assert_eq!(slides_on_disk(&path), 1);
    app.save();
    assert_eq!(slides_on_disk(&path), 2, "Ctrl+S saves with AutoSave off");
    app.set_autosave(true);
    add_slide(&mut app);
    app.save();
    assert_eq!(slides_on_disk(&path), 3, "and with it on");
}

#[test]
fn r10_the_default_applies_until_the_learner_chooses() {
    let mut app = SlideApp::new(Session::new(), crate::Services::default());
    app.set_autosave_default(false);
    assert!(!app.autosave_on());
    app.set_autosave_default(true);
    assert!(app.autosave_on());
}

#[test]
fn r2_only_the_startup_document_and_save_as_targets_are_written() {
    let d = dir("targets");
    let startup = deck(&d.join("Startup.pptx"), 1);
    let other = deck(&d.join("Other.pptx"), 1);
    let mut app = app_with(&startup);
    // ［開く］で開いた別の pptx
    app.open_path(&other).unwrap();
    assert_eq!(block(app.session.active().unwrap()), Some(Block::NotTarget));
    add_slide(&mut app);
    // 名前の無い新しい文書
    app.run("file.new", json!({})).unwrap();
    assert_eq!(block(app.session.active().unwrap()), Some(Block::NoFile));
    add_slide(&mut app);
    settle(&mut app, 0.0);
    settle(&mut app, 60.0);
    app.flush_autosave().unwrap();
    assert_eq!(slides_on_disk(&other), 1, "a file opened with Open is not written");
    assert!(app.session.active().unwrap().is_dirty(), "an untitled presentation is not written");
    // 名前を付けて保存した先は書く
    let named = d.join("Named.pptx").to_string_lossy().to_string();
    app.run("file.saveAs", json!({"path": named})).unwrap();
    add_slide(&mut app);
    app.flush_autosave().unwrap();
    assert_eq!(slides_on_disk(&named), 3);
}

#[test]
fn r3_a_template_stays_a_template_and_a_show_stays_a_show() {
    let d = dir("kinds");
    for (file, kind) in [("Plan.potx", "template"), ("Talk.ppsx", "slideshow"), ("Deck.pptx", "presentation")] {
        let path = deck(&d.join(file), 1);
        let mut app = app_with(&path);
        app.show = None;
        add_slide(&mut app);
        app.flush_autosave().unwrap();
        assert_eq!(slides_on_disk(&path), 2, "{file}");
        assert_eq!(package_kind(&path), kind, "{file}");
    }
}

#[test]
fn r3_save_as_pdf_or_outline_is_a_copy_and_the_document_keeps_its_file() {
    let d = dir("copies");
    let path = deck(&d.join("Deck.pptx"), 1);
    let mut app = app_with(&path);
    add_slide(&mut app);
    for copy in ["Deck.pdf", "Deck.txt"] {
        let copy = d.join(copy).to_string_lossy().to_string();
        app.run("file.saveAs", json!({"path": copy})).unwrap();
        assert!(std::path::Path::new(&copy).exists(), "{copy}");
        let st = app.session.active().unwrap();
        assert_eq!(st.path.as_deref(), Some(path.as_str()), "the open presentation stays {path}");
        assert_eq!(block(st), None, "and AutoSave keeps writing it");
    }
    assert!(std::fs::read(d.join("Deck.pdf")).unwrap().starts_with(b"%PDF"), "a PDF, not presentation bytes");
    app.flush_autosave().unwrap();
    assert_eq!(slides_on_disk(&path), 2);
}

#[test]
fn r3_a_file_whose_name_names_no_presentation_format_is_not_written() {
    let d = dir("format");
    let path = deck(&d.join("Deck.pptx"), 1);
    let mut app = app_with(&path);
    let st = app.session.active_mut().unwrap();
    st.path = Some(d.join("Deck.odp").to_string_lossy().to_string());
    assert_eq!(block(app.session.active().unwrap()), Some(Block::Format));
}

#[test]
fn r4_save_as_writes_the_pending_changes_to_the_old_file_first_then_only_the_new_one() {
    let d = dir("saveas");
    let old = deck(&d.join("Draft.pptx"), 1);
    let new = d.join("Final.pptx").to_string_lossy().to_string();
    let mut app = app_with(&old);
    add_slide(&mut app);
    app.run("file.saveAs", json!({"path": new})).unwrap();
    assert_eq!(slides_on_disk(&old), 2, "the change made before Save As reached the original");
    assert_eq!(slides_on_disk(&new), 2);
    add_slide(&mut app);
    settle(&mut app, 0.0);
    settle(&mut app, QUIET_SECS + 1.0);
    assert_eq!(slides_on_disk(&new), 3);
    assert_eq!(slides_on_disk(&old), 2, "nothing after the switch goes to the old file");
}

#[test]
fn r4_a_save_in_flight_for_the_old_path_does_not_mark_the_new_file_saved() {
    let d = dir("inflight");
    let old = deck(&d.join("Draft.pptx"), 1);
    let new = d.join("Final.pptx").to_string_lossy().to_string();
    let mut app = app_with(&old);
    app.autosave_tick(0.0);
    add_slide(&mut app);
    app.autosave_tick(0.0);
    app.autosave_tick(QUIET_SECS);
    assert!(app.autosave.job.is_some(), "writing on a thread");
    app.run("file.saveAs", json!({"path": new})).unwrap();
    add_slide(&mut app);
    app.poll_autosave(true).unwrap();
    assert!(app.session.active().unwrap().is_dirty(), "the late save was for the old file");
    assert_eq!(slides_on_disk(&old), 2);
    app.flush_autosave().unwrap();
    assert_eq!(slides_on_disk(&new), 3);
    assert_eq!(slides_on_disk(&old), 2);
}

#[test]
fn a_late_autosave_never_overwrites_a_newer_ctrl_s() {
    let d = dir("order");
    let path = deck(&d.join("Deck.pptx"), 1);
    let mut app = app_with(&path);
    app.autosave_tick(0.0);
    add_slide(&mut app);
    app.autosave_tick(0.0);
    app.autosave_tick(QUIET_SECS);
    assert!(app.autosave.job.is_some());
    add_slide(&mut app);
    app.save();
    app.poll_autosave(true).unwrap();
    assert_eq!(slides_on_disk(&path), 3);
    assert!(!app.session.active().unwrap().is_dirty());
}

#[test]
fn saves_are_spaced_out() {
    let d = dir("gap");
    let path = deck(&d.join("Deck.pptx"), 1);
    let mut app = app_with(&path);
    app.autosave_tick(0.0);
    add_slide(&mut app);
    app.autosave_tick(0.0);
    settle(&mut app, QUIET_SECS);
    add_slide(&mut app);
    let t = QUIET_SECS + 0.1;
    app.autosave_tick(t);
    settle(&mut app, t + QUIET_SECS);
    assert_eq!(slides_on_disk(&path), 2, "the next save waits for the gap");
    settle(&mut app, QUIET_SECS + GAP_SECS);
    assert_eq!(slides_on_disk(&path), 3);
}

#[test]
fn r6_read_only_and_final_presentations_are_not_written_and_protection_is_kept() {
    let d = dir("protect");
    // 書き込みパスワード付き：読み取り専用で開くと書かない
    let mut s = Session::with_new();
    s.execute("file.setModifyPassword", &json!({"password": "pw"})).unwrap();
    let locked = d.join("Locked.pptx").to_string_lossy().to_string();
    s.execute("file.saveAs", &json!({"path": locked})).unwrap();
    let mut app = app_with(&locked);
    assert_eq!(block(app.session.active().unwrap()), Some(Block::ReadOnly), "not unlocked yet");
    app.run("file.unlock", json!({"readOnly": true})).unwrap();
    add_slide(&mut app);
    app.flush_autosave().unwrap();
    assert_eq!(slides_on_disk(&locked), 1, "opened read-only: the file stays as it was");
    // パスワードで開けば書き、書き込みパスワードは残る
    let mut app = app_with(&locked);
    app.run("file.unlock", json!({"password": "pw"})).unwrap();
    add_slide(&mut app);
    app.flush_autosave().unwrap();
    let bytes = std::fs::read(&locked).unwrap();
    let back = deckcraft_engine::cmd::file::open_presentation(&locked, &bytes).unwrap();
    assert_eq!(back.slides.len(), 2);
    assert!(back.modify_verifier.is_some(), "the password to modify is kept");

    // 最終版：印はすぐ書き、そのあとは書かない
    let path = deck(&d.join("Final.pptx"), 1);
    let mut app = app_with(&path);
    app.run("file.markFinal", json!({})).unwrap();
    app.flush_autosave().unwrap();
    let bytes = std::fs::read(&path).unwrap();
    assert!(deckcraft_engine::cmd::file::open_presentation(&path, &bytes).unwrap().props.mark_as_final, "the mark reaches the file");
    assert_eq!(block(app.session.active().unwrap()), Some(Block::Final));
    // 最終版で開いた文書も書かない
    let app = app_with(&path);
    assert_eq!(block(app.session.active().unwrap()), Some(Block::Final));
}

#[test]
fn r7_nothing_is_written_during_a_dialog_or_a_slide_show_and_it_is_written_after() {
    let d = dir("busy");
    let path = deck(&d.join("Deck.pptx"), 1);
    let mut app = app_with(&path);
    // 理由は表示の言語で返る（BrowserOS の演習では日本語）
    crate::i18n::set_current(crate::i18n::Lang::from_code("ja").unwrap());
    app.autosave_tick(0.0);
    add_slide(&mut app);
    app.dialog = Some(crate::dialogs::Dialog::new("properties"));
    settle(&mut app, 0.0);
    settle(&mut app, 60.0);
    assert_eq!(slides_on_disk(&path), 1, "not while a dialog is open");
    assert!(app.flush_autosave().unwrap_err().contains("ダイアログを閉じてから"));
    app.dialog = None;

    app.start_show(0, false);
    settle(&mut app, 120.0);
    assert_eq!(slides_on_disk(&path), 1, "not during the slide show");
    assert!(app.flush_autosave().unwrap_err().contains("スライド ショーを終了してから"));
    app.show.as_mut().unwrap().rehearse = true;
    assert!(app.flush_autosave().unwrap_err().contains("リハーサルを終了してから"));
    app.show = None;
    settle(&mut app, 180.0);
    assert_eq!(slides_on_disk(&path), 2, "written once it is over");
    crate::i18n::set_current(crate::i18n::Lang::EN);
}

#[test]
fn r7_an_ime_composition_waits_and_the_flush_commits_it() {
    let d = dir("ime");
    let path = deck(&d.join("Deck.pptx"), 1);
    let mut app = app_with(&path);
    app.run("insert.textBox", json!({})).unwrap();
    app.session.compose_text("にほん", None).unwrap();
    assert!(app.session.active().unwrap().composition.is_some());
    settle(&mut app, 0.0);
    settle(&mut app, 60.0);
    let bytes = std::fs::read(&path).unwrap();
    let back = deckcraft_engine::cmd::file::open_presentation(&path, &bytes).unwrap();
    assert!(back.slides[0].shapes.len() < app.session.active().unwrap().doc.slides[0].shapes.len(), "not while composing");
    app.flush_autosave().unwrap();
    assert!(app.session.active().unwrap().composition.is_none());
    assert!(!app.session.active().unwrap().is_dirty());
}

#[test]
fn r8_rehearsed_timings_and_properties_are_saved() {
    let d = dir("r8");
    let path = deck(&d.join("Deck.pptx"), 2);
    let mut app = app_with(&path);
    // リハーサルの終わりに show.rs が記録するのと同じコマンド
    app.run("transition.timing", json!({"index": 1, "after": 4200})).unwrap();
    app.run("file.properties", json!({"title": "発表"})).unwrap();
    app.flush_autosave().unwrap();
    let bytes = std::fs::read(&path).unwrap();
    let back = deckcraft_engine::cmd::file::open_presentation(&path, &bytes).unwrap();
    assert_eq!(back.slides[1].transition.as_ref().and_then(|t| t.advance_after_ms), Some(4200));
    assert_eq!(back.props.title, "発表");
}

#[test]
fn r9_undo_and_redo_work_after_a_save() {
    let d = dir("undo");
    let path = deck(&d.join("Deck.pptx"), 1);
    let mut app = app_with(&path);
    add_slide(&mut app);
    app.flush_autosave().unwrap();
    assert_eq!(slides_on_disk(&path), 2);
    app.run("edit.undo", json!({})).unwrap();
    assert_eq!(app.session.active().unwrap().doc.slides.len(), 1);
    assert!(app.session.active().unwrap().is_dirty(), "the undo is a change to save");
    app.flush_autosave().unwrap();
    assert_eq!(slides_on_disk(&path), 1);
    app.run("edit.redo", json!({})).unwrap();
    assert_eq!(app.session.active().unwrap().doc.slides.len(), 2);
}

#[test]
fn flush_writes_the_pending_change_at_once_and_waits_for_one_in_flight() {
    let d = dir("flush");
    let path = deck(&d.join("Deck.pptx"), 1);
    let mut app = app_with(&path);
    assert_eq!(app.flush_autosave(), Ok(()), "nothing pending");
    add_slide(&mut app);
    app.flush_autosave().unwrap();
    assert_eq!(slides_on_disk(&path), 2, "no need to wait for the quiet time");
    app.autosave_tick(10.0);
    add_slide(&mut app);
    app.autosave_tick(10.0);
    app.autosave_tick(10.0 + QUIET_SECS);
    assert!(app.autosave.job.is_some());
    app.flush_autosave().unwrap();
    assert!(app.autosave.job.is_none());
    assert_eq!(slides_on_disk(&path), 3);
}

#[test]
fn flush_commits_the_notes_being_typed() {
    let d = dir("notes");
    let path = deck(&d.join("Deck.pptx"), 1);
    let mut app = app_with(&path);
    let uid = app.session.active().unwrap().uid;
    let mut body = deckcraft_model::text::TextBody::default();
    deckcraft_model::edit::replace_text(&mut body, "話すこと");
    app.notes_buf = (uid, 0, crate::notes::Draft { text: "話すこと".into(), body, edited: true });
    app.flush_autosave().unwrap();
    let bytes = std::fs::read(&path).unwrap();
    let back = deckcraft_engine::cmd::file::open_presentation(&path, &bytes).unwrap();
    assert_eq!(back.slides[0].notes.text(), "話すこと");
}

#[test]
fn the_title_bar_has_the_autosave_switch() {
    use egui_kittest::kittest::Queryable;
    let d = dir("switch");
    let path = deck(&d.join("Deck.pptx"), 1);
    let app = app_with(&path);
    let mut harness = egui_kittest::Harness::builder().with_size(egui::vec2(1200.0, 800.0)).build_ui_state(
        |ui, app: &mut SlideApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        app,
    );
    harness.run_steps(3);
    harness.get_by_role_and_label(egui::accesskit::Role::CheckBox, "AutoSave").click();
    harness.run_steps(2);
    assert!(!harness.state().autosave_on());
    assert_eq!(harness.state().ui.autosave, Some(false));
}

/// 同じファイルを 2 つの窓（別のプロセス）で開いたとき：片方が書いたあと、もう片方は上書きしない
#[test]
fn a_file_changed_in_another_window_is_not_overwritten_until_ctrl_s() {
    let d = dir("conflict");
    let path = deck(&d.join("Deck.pptx"), 1);
    let mut first = app_with(&path);
    let mut second = app_with(&path);
    add_slide(&mut first);
    first.flush_autosave().unwrap();
    assert_eq!(slides_on_disk(&path), 2);

    // もう片方の窓の編集は、別の窓の変更を消さない
    second.run("insert.textBox", json!({})).unwrap();
    let err = second.flush_autosave().unwrap_err();
    assert_eq!(err, Block::Changed.reason());
    assert_eq!(slides_on_disk(&path), 2, "the other window's slide is still there");
    let st = second.session.active().unwrap();
    assert!(st.file_changed && st.is_dirty());
    assert_eq!(second.autosave_block(st), Some(Block::Changed));
    assert!(second.status.as_ref().is_some_and(|(m, _)| m == Block::Changed.reason()), "the reason is in the status bar");
    // 自動保存は止まったまま。［できた！］の前の書き出しも理由を返し続ける
    settle(&mut second, 0.0);
    settle(&mut second, 60.0);
    assert_eq!(slides_on_disk(&path), 2);
    assert_eq!(second.flush_autosave().unwrap_err(), Block::Changed.reason());

    // 学習者が自分で保存すると上書きし、印を取り直して自動保存を再開する
    second.save();
    assert_eq!(slides_on_disk(&path), 1, "Ctrl+S overwrites");
    let st = second.session.active().unwrap();
    assert!(!st.file_changed);
    assert_eq!(st.file_stamp, deckcraft_engine::io::file_stamp(&path));
    add_slide(&mut second);
    second.flush_autosave().unwrap();
    assert_eq!(slides_on_disk(&path), 2);
    // 今度は先の窓が、別の窓の変更に気づく番
    add_slide(&mut first);
    assert_eq!(first.flush_autosave().unwrap_err(), Block::Changed.reason());
    assert_eq!(slides_on_disk(&path), 2);
}

/// 裏のスレッドで書くときも、書く直前に比べる
#[test]
fn the_background_save_checks_the_file_before_writing() {
    let d = dir("conflict-thread");
    let path = deck(&d.join("Deck.pptx"), 1);
    let mut app = app_with(&path);
    let mut other = app_with(&path);
    app.autosave_tick(0.0);
    add_slide(&mut app);
    app.autosave_tick(0.0);
    add_slide(&mut other);
    add_slide(&mut other);
    other.flush_autosave().unwrap();
    app.autosave_tick(QUIET_SECS);
    assert!(app.autosave.job.is_some(), "writing on a thread");
    assert!(app.poll_autosave(true).is_err());
    assert_eq!(slides_on_disk(&path), 3, "the other window's save is kept");
    assert!(app.session.active().unwrap().file_changed);
}

/// 自分の書き込みで変わった印は、ほかのプロセスの変更として数えない
#[test]
fn its_own_saves_are_not_taken_for_changes_elsewhere() {
    let d = dir("own");
    let path = deck(&d.join("Deck.pptx"), 1);
    let mut app = app_with(&path);
    for n in 2..6 {
        add_slide(&mut app);
        if n % 2 == 0 {
            app.flush_autosave().unwrap();
        } else {
            app.save();
        }
        assert_eq!(slides_on_disk(&path), n);
        assert_eq!(app.session.active().unwrap().file_stamp, deckcraft_engine::io::file_stamp(&path));
    }
    app.autosave_tick(100.0);
    add_slide(&mut app);
    app.autosave_tick(100.0);
    settle(&mut app, 100.0 + QUIET_SECS);
    assert_eq!(slides_on_disk(&path), 6);
    assert!(!app.session.active().unwrap().file_changed);
}

/// 自動保存が書けなかったまま未保存の編集が残るとき、書き出しは書き直し、書けなければ Ok を返さない
#[test]
fn flush_does_not_report_success_while_a_failed_save_leaves_changes_unsaved() {
    let d = dir("failed");
    let path = deck(&d.join("Deck.pptx"), 1);
    let mut app = app_with(&path);
    app.autosave_tick(0.0);
    add_slide(&mut app);
    app.autosave_tick(0.0);
    std::fs::remove_dir_all(&d).unwrap();
    app.autosave_tick(QUIET_SECS);
    assert!(app.poll_autosave(true).is_err());
    assert!(app.autosave.failed.contains(&app.session.active().unwrap().uid), "the background save failed");
    assert!(app.flush_autosave().is_err(), "still unsaved: not Ok");
    // 書けるようになれば、書き出しが書き直す
    std::fs::create_dir_all(&d).unwrap();
    app.flush_autosave().unwrap();
    assert_eq!(slides_on_disk(&path), 2);
    assert!(!app.autosave.failed.contains(&app.session.active().unwrap().uid));
}

#[test]
fn the_reasons_are_translated() {
    let ja = crate::i18n::Lang::from_code("ja").unwrap();
    for reason in [
        Block::Changed.reason(),
        "End the rehearsal, then press Done again",
        "End the slide show, then press Done again",
        "Close the dialog, then press Done again",
        "Wait for the file to open, then press Done again",
        "Finish moving the shape, then press Done again",
    ] {
        assert!(crate::i18n::has(ja, reason), "{reason}");
    }
    assert_eq!(
        crate::i18n::tr(ja, Block::Changed.reason()),
        "このファイルは別の窓で変更されたので、自動保存を止めました。保存（Ctrl+S）で上書きできます"
    );
}
