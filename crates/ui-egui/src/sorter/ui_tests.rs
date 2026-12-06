//! App selection mapping, section fold identity, rename isolation, Outline placeholders and the Outline's keys.

use craft::behavior::PartKey;
use craft::ui::runtime::inspect;
use deckcraft_engine::Session;
use egui::{Pos2, accesskit::Role};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;

use crate::Services;
use crate::test_harness::Framed;

fn harness(with_sections: bool) -> Harness<'static, Framed> {
    let mut s = Session::with_new();
    for _ in 0..3 {
        s.execute("slide.new", &json!({})).unwrap();
    }
    if with_sections {
        s.execute("section.add", &json!({"name": "Alpha", "at": 0})).unwrap();
        s.execute("section.add", &json!({"name": "Beta", "at": 2})).unwrap();
    }
    let mut h = crate::test_harness::harness_framed(
        s,
        Services::default(),
        Harness::builder().with_size(egui::vec2(1400.0, 900.0)).with_step_dt(1.0 / 60.0),
        |app, ui| {
            let rerun = ui.input(|input| !input.events.is_empty());
            app.logic(ui.ctx());
            let _ = inspect::record(ui, egui::Id::unique("sorter-trial"), |ui| app.ui(ui));
            // egui supplies events to the first pass only; rerunning that frame must not repeat them.
            if rerun {
                craft::ui::runtime::frame::discard_pass(ui.ctx(), "exercise the input frame's second pass");
            }
        },
    );
    h.state_mut().ui.view = crate::ViewMode::Sorter;
    h.run_steps(3);
    h
}

fn section_names(h: &Harness<'_, Framed>) -> Vec<String> {
    h.state().session.active().unwrap().doc.sections.iter().map(|s| s.name.clone()).collect()
}

fn section_slides(h: &Harness<'_, Framed>) -> Vec<Vec<u32>> {
    h.state().session.active().unwrap().doc.sections.iter().map(|s| s.slides.iter().map(|id| id.0).collect()).collect()
}

fn double_click(h: &mut Harness<'_, Framed>, p: Pos2) {
    h.hover_at(p);
    h.run_steps(1);
    for _ in 0..2 {
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
            h.run_steps(1);
        }
    }
    h.run_steps(2);
}

/// Presses at `from`, moves to `to` in a few steps and releases there.
pub(crate) fn drag(h: &mut Harness<'_, Framed>, from: Pos2, to: Pos2) {
    h.hover_at(from);
    h.run_steps(1);
    h.drag_at(from);
    h.run_steps(1);
    for i in 1..=6 {
        let t = i as f32 / 6.0;
        h.hover_at(from + (to - from) * t);
        h.run_steps(1);
    }
    h.drop_at(to);
    h.run_steps(3);
}

fn fold(h: &mut Harness<'_, Framed>, group: usize) {
    let record = inspect::recorded(&h.ctx, egui::Id::unique("sorter-trial")).unwrap();
    let disclosure = record.hits.iter().find(|hit| hit.part == Some(PartKey::new("group_toggle").at(group as u64))).unwrap().rect.center();
    h.hover_at(disclosure);
    h.run_steps(1);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: disclosure, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
        h.run_steps(1);
    }
    h.run_steps(2);
}

fn header_rect(h: &Harness<'_, Framed>, index: usize) -> egui::Rect {
    let names = section_names(h);
    let record = inspect::recorded(&h.ctx, egui::Id::unique("sorter-trial")).unwrap();
    let label = record
        .elements
        .iter()
        .filter_map(|element| element.facts.as_ref())
        .filter_map(|facts| facts.name.as_ref())
        .find(|label| label.starts_with(&names[index]))
        .unwrap();
    h.get_by_role_and_label(Role::Heading, label).rect()
}

fn slide_order(h: &Harness<'_, Framed>) -> Vec<u32> {
    h.state().session.active().unwrap().doc.slides.iter().map(|s| s.id.0).collect()
}

fn selected_slides(h: &Harness<'_, Framed>) -> Vec<u32> {
    h.state().session.active().unwrap().selection.slides.iter().map(|s| s.0).collect()
}

fn selected(h: &Harness<'_, Framed>) -> Vec<usize> {
    let st = h.state().session.active().unwrap();
    let mut v: Vec<usize> = st.selection.slides.iter().filter_map(|id| st.doc.slide_index(*id)).collect();
    v.sort_unstable();
    v
}

#[test]
fn collapse_hides_that_sections_slides_and_expand_brings_them_back() {
    let mut h = harness(true);
    let names = section_names(&h);
    let before = section_slides(&h);
    let alpha: Vec<_> = (1..=before[0].len()).map(|n| n.to_string()).collect();
    let beta: Vec<_> = (before[0].len() + 1..=slide_order(&h).len()).map(|n| n.to_string()).collect();
    for label in alpha.iter().chain(&beta) {
        assert!(h.query_by_label(label).is_some());
    }
    fold(&mut h, 1);
    for label in &alpha {
        assert!(h.query_by_label(label).is_some(), "the other section remains visible");
    }
    for label in &beta {
        assert!(h.query_by_label(label).is_none(), "folding hides this section's tiles");
    }
    assert_eq!(section_names(&h), names);
    assert_eq!(section_slides(&h), before);
    h.run_steps(40);
    fold(&mut h, 1);
    for label in &beta {
        assert!(h.query_by_label(label).is_some(), "expanding restores every tile");
    }
}

#[test]
fn double_click_renames_and_switching_documents_drops_the_draft() {
    let mut h = harness(true);
    let mut names = section_names(&h);
    let beta = header_rect(&h, 1).center();
    double_click(&mut h, beta);
    assert!(h.query_all_by_role(Role::TextInput).any(|node| node.is_focused()));
    let renamed = "Gamma";
    h.event(egui::Event::Text(renamed.into()));
    h.run_steps(1);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    names[1] = renamed.to_owned();
    assert_eq!(section_names(&h), names);

    h.run_steps(40);
    let gamma = header_rect(&h, 1).center();
    double_click(&mut h, gamma);
    h.event(egui::Event::Text("Cancelled title".into()));
    h.run_steps(1);
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert_eq!(section_names(&h), names, "Escape leaves the section unchanged");

    h.run_steps(40);
    let gamma = header_rect(&h, 1).center();
    double_click(&mut h, gamma);
    h.event(egui::Event::Text("Draft".into()));
    h.run_steps(1);
    h.state_mut().run("file.new", json!({})).unwrap();
    h.run_steps(2);
    let other = section_names(&h);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert_eq!(section_names(&h), other, "a draft cannot rename another document");
    h.state_mut().session.set_active(0);
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert_eq!(section_names(&h), names, "returning cannot commit an abandoned draft");
}

#[test]
fn dragging_a_section_moves_it_and_keeps_it_collapsed() {
    let mut h = harness(true);
    let before = section_slides(&h);
    let names = section_names(&h);
    fold(&mut h, 1);
    let (alpha, beta) = (header_rect(&h, 0), header_rect(&h, 1));
    assert!(beta.top() > alpha.bottom());
    drag(&mut h, beta.center(), alpha.center_top());
    assert_eq!(section_names(&h), names.into_iter().rev().collect::<Vec<_>>());
    let after = section_slides(&h);
    assert_eq!(after, before.into_iter().rev().collect::<Vec<_>>());
    assert_eq!(slide_order(&h), after.iter().flatten().copied().collect::<Vec<_>>(), "slides follow their sections");
    let st = h.state().session.active().unwrap();
    let fold_key = (st.uid, after[0][0]);
    assert!(h.state().sorter.collapsed.contains(&fold_key), "fold state follows the first slide");
    for n in 1..=after[0].len() {
        assert!(h.query_by_label(&n.to_string()).is_none(), "the moved section stays folded");
    }
    for n in after[0].len() + 1..=slide_order(&h).len() {
        assert!(h.query_by_label(&n.to_string()).is_some(), "the other section stays open");
    }
}

#[test]
fn ctrl_a_selects_every_slide() {
    let mut h = harness(false);
    let all = slide_order(&h);
    assert!(selected_slides(&h).len() < all.len());
    h.key_combination_modifiers(egui::Modifiers::COMMAND, &[egui::Key::A]);
    h.run_steps(2);
    let mut selected = selected_slides(&h);
    selected.sort_unstable();
    let mut all = all;
    all.sort_unstable();
    assert_eq!(selected, all, "Select All reaches the Sorter before any click");
}

#[test]
fn shift_and_ctrl_shift_clicks_select_ranges() {
    use egui::Modifiers;
    let mut h = harness(false);
    let click = |h: &mut Harness<'_, Framed>, n: usize, modifiers: Modifiers| {
        h.get_by_label(&n.to_string()).click_modifiers(modifiers);
        h.run_steps(2);
    };
    click(&mut h, 2, Modifiers::NONE);
    click(&mut h, 4, Modifiers::SHIFT);
    assert_eq!(selected(&h), (1..4).collect::<Vec<_>>());
    assert_eq!(h.state().session.active().unwrap().selection.slide, 3);
    click(&mut h, 1, Modifiers::SHIFT);
    assert_eq!(selected(&h), (0..2).collect::<Vec<_>>(), "a later range retains the original anchor");
    h.run_steps(40);
    click(&mut h, 1, Modifiers::NONE);
    click(&mut h, 3, Modifiers::COMMAND);
    assert_eq!(selected(&h), vec![0, 2]);
    assert_eq!(h.state().session.active().unwrap().selection.slide, 2);
    click(&mut h, 4, Modifiers::COMMAND | Modifiers::SHIFT);
    assert_eq!(selected(&h), vec![0, 2, 3]);
    assert_eq!(h.state().session.active().unwrap().selection.slide, 3);
}

#[test]
fn the_outline_view_leaves_footer_date_and_slide_number_out() {
    let mut s = Session::with_new();
    s.execute("slide.new", &json!({"layout": "titleAndContent", "title": "Agenda", "body": "First point\nSecond point"})).unwrap();
    s.execute(
        "design.headerFooter",
        &json!({"footer": true, "footerText": "Company Confidential", "slideNumber": true, "date": true, "dateText": "1 May 2026"}),
    )
    .unwrap();
    let st = s.active().unwrap();
    let slide = &st.doc.slides[st.selection.slide];
    let excluded: Vec<_> = slide
        .shapes
        .iter()
        .filter(|shape| shape.ph_type().is_some_and(|kind| kind.is_footer_kind()))
        .filter_map(|shape| shape.text.as_ref())
        .map(|text| text.text())
        .filter(|text| !text.is_empty())
        .collect();
    assert!(!excluded.is_empty(), "the slide contains footer placeholders");
    let included: Vec<_> = slide
        .shapes
        .iter()
        .filter(|shape| !shape.ph_type().is_some_and(|kind| kind.is_footer_kind()))
        .filter_map(|shape| shape.text.as_ref())
        .map(|text| text.text())
        .filter(|text| !text.is_empty())
        .collect();
    let mut h = crate::test_harness::harness_framed(s, Services::default(), Harness::builder().with_size(egui::vec2(1400.0, 900.0)), |app, ui| {
        app.logic(ui.ctx());
        crate::panels::show_editor(app, ui);
    });
    h.state_mut().ui.view = crate::ViewMode::Outline;
    h.run_steps(3);
    let words = craft::ui::runtime::env::Env::of_root(&h.ctx).words::<super::SorterWords>();
    let values: Vec<_> =
        h.query_all_by_role(Role::TextInput).chain(h.query_all_by_role(Role::MultilineTextInput)).filter_map(|node| node.value()).collect();
    assert!(h.query_all_by_role_and_label(Role::TextInput, words.slide_title.as_str()).next().is_some());
    // The body is a multi-line field, which the framework exposes with its own role.
    assert!(h.query_all_by_role_and_label(Role::MultilineTextInput, words.slide_text.as_str()).next().is_some());
    // Each paragraph is a line of its own in the Outline.
    for text in included.iter().flat_map(|text| text.split('\n')) {
        assert!(values.iter().any(|value| value == text), "title and body belong in the Outline");
    }
    for text in excluded {
        assert!(!values.contains(&text), "footer, date and slide number stay out of Outline fields");
    }
}

/// A command that puts another slide in the current place (a delete, its undo) reveals that slide in the thumbnails
/// pane and the sorter, as a move to another place does, so the pane never keeps an offset with the current slide out
/// of view.
#[test]
fn a_new_current_slide_at_the_same_place_is_revealed() {
    let mut h = harness(false);
    let current = |h: &Harness<'static, Framed>| h.state().session.active().and_then(|d| d.current_slide().map(|slide| slide.id));
    h.state_mut().run("slide.go", json!({"index": 0})).unwrap();
    h.state_mut().slide_reveal = None;
    h.state_mut().run("slide.delete", json!({})).unwrap();
    assert_eq!(h.state().session.active().unwrap().selection.slide, 0, "the next slide takes the deleted one's place");
    assert_eq!(h.state_mut().slide_reveal.take(), current(&h), "the slide now at the place is revealed");
    h.state_mut().run("edit.undo", json!({})).unwrap();
    assert_eq!(h.state_mut().slide_reveal.take(), current(&h), "the slide the undo puts back is revealed");
}

/// Every Outline slide has a title field, also a slide whose layout has no title placeholder, and a long body
/// paragraph wraps over several lines of the pane instead of being cut on one.
#[test]
fn the_outline_gives_every_slide_a_title_field_and_wraps_long_paragraphs() {
    let mut s = Session::with_new();
    let long = "Aurora forms where charged particles from the sun meet the magnetic field and the upper air. ".repeat(4);
    s.execute("slide.new", &json!({"layout": "titleAndContent", "title": "Aurora", "body": long.trim()})).unwrap();
    s.execute("slide.new", &json!({"layout": "blank"})).unwrap();
    let slides = s.active().unwrap().doc.slides.len();
    let mut h = crate::test_harness::harness_framed(s, Services::default(), Harness::builder().with_size(egui::vec2(1400.0, 900.0)), |app, ui| {
        app.logic(ui.ctx());
        crate::panels::show_editor(app, ui);
    });
    h.state_mut().ui.view = crate::ViewMode::Outline;
    h.run_steps(3);
    let words = craft::ui::runtime::env::Env::of_root(&h.ctx).words::<super::SorterWords>();
    let titles: Vec<_> = h.query_all_by_role_and_label(Role::TextInput, words.slide_title.as_str()).collect();
    assert_eq!(titles.len(), slides, "each slide has its title field, with or without a title placeholder");
    let line = titles[0].rect().height();
    let body = h
        .query_all_by_role_and_label(Role::MultilineTextInput, words.slide_text.as_str())
        .find(|node| node.value().is_some_and(|value| value == long.trim()))
        .expect("the long body shows in the Outline");
    assert!(body.rect().height() > 2.0 * line, "the long paragraph wraps: {} against a title line of {line}", body.rect().height());
}

/// The Outline on the editor's pane, from a deck of a title slide and one "titleAndContent" slide per `(title, body)`.
fn outline_harness(slides: &[(&str, &str)]) -> Harness<'static, Framed> {
    let mut s = Session::with_new();
    for (title, body) in slides {
        s.execute("slide.new", &json!({"layout": "titleAndContent", "title": title, "body": body})).unwrap();
    }
    let mut h = crate::test_harness::harness_framed(
        s,
        Services::default(),
        Harness::builder().with_size(egui::vec2(1400.0, 900.0)).with_step_dt(1.0 / 60.0),
        |app, ui| {
            app.logic(ui.ctx());
            crate::panels::show_editor(app, ui);
        },
    );
    h.state_mut().ui.view = crate::ViewMode::Outline;
    h.run_steps(3);
    h
}

/// Puts the caret in a line of slide `slide` at byte `caret`: its title, or paragraph `para` of its body.
fn focus_line(h: &mut Harness<'_, Framed>, slide: usize, title: bool, para: usize, caret: usize) {
    let st = h.state().session.active().unwrap();
    let s = &st.doc.slides[slide];
    let shape = s
        .shapes
        .iter()
        .find(|x| if title { x.ph_type().is_some_and(|k| k.is_title()) } else { x.ph_type().is_some_and(|k| !k.is_title() && !k.is_footer_kind()) })
        .map(|x| x.id.0);
    let key = (st.uid, s.id.0, shape, para, title);
    h.ctx.data_mut(|d| d.insert_temp(super::pending_focus_id(key.0), super::FocusLine { key, caret, passes: 6 }));
    h.run_steps(6);
}

fn press(h: &mut Harness<'_, Framed>, key: egui::Key, modifiers: egui::Modifiers) {
    h.key_press_modifiers(modifiers, key);
    h.run_steps(3);
}

fn type_text(h: &mut Harness<'_, Framed>, text: &str) {
    h.event(egui::Event::Text(text.into()));
    h.run_steps(3);
}

/// The outline writes a line's typing to the slide when the line loses the caret.
fn blur(h: &mut Harness<'_, Framed>) {
    let focused = h.ctx.memory(|m| m.focused()).expect("a line of the outline has the caret");
    h.ctx.memory_mut(|m| m.surrender_focus(focused));
    h.run_steps(3);
}

/// Each slide's title and body lines as (level, text).
fn outline_of(h: &Harness<'_, Framed>) -> Vec<(String, Vec<(u8, String)>)> {
    let doc = &h.state().session.active().unwrap().doc;
    doc.slides
        .iter()
        .map(|s| {
            let body = s
                .shapes
                .iter()
                .find(|x| x.ph_type().is_some_and(|k| !k.is_title() && !k.is_footer_kind()))
                .and_then(|x| x.text.as_ref())
                .map(|t| t.paragraphs.iter().filter(|p| !p.is_empty()).map(|p| (p.level, p.text())).collect())
                .unwrap_or_default();
            (s.title(), body)
        })
        .collect()
}

fn lines(v: &[(u8, &str)]) -> Vec<(u8, String)> {
    v.iter().map(|(level, text)| (*level, (*text).to_string())).collect()
}

fn no_shape_error(h: &Harness<'_, Framed>) {
    assert!(h.state().status.as_ref().is_none_or(|(m, _)| !m.contains("no such shape")), "{:?}", h.state().status);
}

/// QA ppt-l2-outline-view: Enter in a body line starts a line at the same level, Tab moves it a level down and
/// Shift+Tab a level up (never read as a plain Tab), and the caret stays in the line: what is typed next lands there,
/// not in another field the focus moved on to.
#[test]
fn outline_tab_and_shift_tab_change_the_level_and_keep_the_caret() {
    let mut h = outline_harness(&[("First", "")]);
    focus_line(&mut h, 1, false, 0, 0);
    type_text(&mut h, "Point");
    press(&mut h, egui::Key::Enter, egui::Modifiers::NONE);
    type_text(&mut h, "Detail");
    press(&mut h, egui::Key::Tab, egui::Modifiers::NONE);
    assert_eq!(outline_of(&h)[1].1, lines(&[(0, "Point"), (1, "Detail")]));
    type_text(&mut h, "s");
    press(&mut h, egui::Key::Enter, egui::Modifiers::NONE);
    type_text(&mut h, "More");
    blur(&mut h);
    assert_eq!(outline_of(&h)[1].1, lines(&[(0, "Point"), (1, "Details"), (1, "More")]), "Enter keeps the level of the line");
    focus_line(&mut h, 1, false, 2, 4);
    press(&mut h, egui::Key::Tab, egui::Modifiers::SHIFT);
    assert_eq!(outline_of(&h)[1].1, lines(&[(0, "Point"), (1, "Details"), (0, "More")]), "Shift+Tab is not Tab");
    type_text(&mut h, "!");
    blur(&mut h);
    assert_eq!(outline_of(&h)[1].1, lines(&[(0, "Point"), (1, "Details"), (0, "More!")]));
    no_shape_error(&h);
}

/// Enter in a title starts a slide after it whose title is the text after the caret, and the caret goes to that title.
#[test]
fn outline_enter_in_a_title_adds_a_slide() {
    let mut h = outline_harness(&[("Agenda", "Point")]);
    focus_line(&mut h, 1, true, 0, 3);
    press(&mut h, egui::Key::Enter, egui::Modifiers::NONE);
    type_text(&mut h, "X");
    blur(&mut h);
    let outline = outline_of(&h);
    assert_eq!(outline.len(), 3, "{outline:?}");
    assert_eq!(outline[1], ("Age".to_string(), lines(&[(0, "Point")])));
    assert_eq!(outline[2].0, "Xnda");
}

/// Tab on a title makes the slide text of the previous one: its title a first-level line at the end, its lines a level
/// deeper; the slide goes away and the caret goes on at the end of the demoted line.
#[test]
fn outline_tab_on_a_title_demotes_the_slide() {
    let mut h = outline_harness(&[("First", "A"), ("Second", "B\n\tC")]);
    focus_line(&mut h, 2, true, 0, 6);
    press(&mut h, egui::Key::Tab, egui::Modifiers::NONE);
    type_text(&mut h, "!");
    blur(&mut h);
    let outline = outline_of(&h);
    assert_eq!(outline.len(), 2, "{outline:?}");
    assert_eq!(outline[1], ("First".to_string(), lines(&[(0, "A"), (0, "Second!"), (1, "B"), (2, "C")])));
}

/// Shift+Tab on a first-level line makes it the title of a new slide after this one, with the lines after it a level
/// up as its text.
#[test]
fn outline_shift_tab_on_a_first_level_line_makes_a_slide() {
    let mut h = outline_harness(&[("First", "A\nB\n\tC")]);
    focus_line(&mut h, 1, false, 1, 1);
    press(&mut h, egui::Key::Tab, egui::Modifiers::SHIFT);
    let outline = outline_of(&h);
    assert_eq!(outline.len(), 3, "{outline:?}");
    assert_eq!(outline[1], ("First".to_string(), lines(&[(0, "A")])));
    assert_eq!(outline[2], ("B".to_string(), lines(&[(0, "C")])));
    assert_eq!(h.state().session.active().unwrap().selection.slide, 2);
}

/// QA ppt-l2-outline-view: in the body of a slide that isn't the current one, Enter then Tab demotes the new line, and
/// Shift+Tab on a first-level line makes it a slide. Tab used to fail with "invalid parameters for text.set: no such
/// shape" (the text went to the current slide).
#[test]
fn outline_tab_and_shift_tab_work_on_a_slide_that_is_not_current() {
    let mut h = outline_harness(&[("First", ""), ("Second", "")]);
    focus_line(&mut h, 2, false, 0, 0);
    // Another slide is chosen while the line keeps the caret.
    h.state_mut().run("slide.go", json!({"index": 0})).unwrap();
    h.run_steps(2);
    type_text(&mut h, "Point");
    press(&mut h, egui::Key::Enter, egui::Modifiers::NONE);
    h.state_mut().run("slide.go", json!({"index": 1})).unwrap();
    h.run_steps(2);
    press(&mut h, egui::Key::Tab, egui::Modifiers::NONE);
    type_text(&mut h, "Detail");
    press(&mut h, egui::Key::Enter, egui::Modifiers::NONE);
    type_text(&mut h, "Schedule");
    // The new line is at the level of "Detail": the first Shift+Tab takes it to the first level, the second makes it a slide.
    press(&mut h, egui::Key::Tab, egui::Modifiers::SHIFT);
    press(&mut h, egui::Key::Tab, egui::Modifiers::SHIFT);
    no_shape_error(&h);
    let outline = outline_of(&h);
    assert_eq!(outline.len(), 4, "{outline:?}");
    assert_eq!(outline[1], ("First".to_string(), vec![]));
    assert_eq!(outline[2], ("Second".to_string(), lines(&[(0, "Point"), (1, "Detail")])));
    assert_eq!(outline[3].0, "Schedule");
}

/// Typing in a line, then choosing another slide before the line loses the caret, writes the text to the line's own
/// shape.
#[test]
fn outline_typing_commits_to_its_own_slide_after_switching_slides() {
    let mut h = outline_harness(&[("First", ""), ("Second", "")]);
    focus_line(&mut h, 2, false, 0, 0);
    type_text(&mut h, "Kept");
    h.state_mut().run("slide.go", json!({"index": 1})).unwrap();
    h.run_steps(2);
    blur(&mut h);
    no_shape_error(&h);
    let outline = outline_of(&h);
    assert_eq!(outline[1].1, vec![]);
    assert_eq!(outline[2].1, lines(&[(0, "Kept")]));
}

/// Enter after a title makes a slide; Tab on its empty title demotes it into the previous slide's text and the caret
/// stays on that line, so what is typed next lands there.
#[test]
fn outline_tab_on_a_new_title_keeps_typing_in_the_previous_slide() {
    let mut h = outline_harness(&[("First", "")]);
    focus_line(&mut h, 1, true, 0, 5);
    press(&mut h, egui::Key::Enter, egui::Modifiers::NONE);
    assert_eq!(outline_of(&h).len(), 3, "Enter after the title makes a slide");
    press(&mut h, egui::Key::Tab, egui::Modifiers::NONE);
    type_text(&mut h, "Point");
    blur(&mut h);
    let outline = outline_of(&h);
    assert_eq!(outline.len(), 2, "{outline:?}");
    assert_eq!(outline[1], ("First".to_string(), lines(&[(0, "Point")])));
}
