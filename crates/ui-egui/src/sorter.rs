//! Slide Sorter, Notes Page and the Outline pane.

use std::collections::HashSet;

use craft::behavior::{Selection, SelectionModel as _, keyed};
use craft::text::ui::notes::NotesEditor;
use craft::theme::ControlSize;
use craft::ui::buttons::Button;
use craft::ui::contract::{
    Bind, BodyCx, CollectionEvent, Lazy, Pad, Props as _, ReorderRule, Scroll, Show as _, ShowCollection as _, ShowContainer as _, Sizing,
    WordSetCx as _,
};
use craft::ui::display::{Picture, Shade, Text};
use craft::ui::layout_components::{Row, Stack};
use craft::ui::list::ThumbAspect;
use craft::ui::menu::{Menu, MenuItem};
use craft::ui::primitives::{ContentPainterCx, DocRun, DocText, PaintShape, StrokeWidth, SubmitKey};
use craft::ui::runtime::commands::{CommandRef, CommandScope, CommandState, Commands as _, EditCommands};
use craft::ui::runtime::env::{Env, Label};
use craft::ui::runtime::focus::FocusRequest;
use craft::ui::style::{DataColor, FieldLook, Ink, SurfaceKind, TypeRole};
use craft::ui::text::TextField;
use craft::ui::tile_grid::{CaptionPlace, GridEvent, GridZoom, GroupHeads, PictureEdge, Tile, TileGrid, TileGroup, TileZoom};
use deckcraft_model::{Presentation, SlideId};
use egui::{Color32, CornerRadius, Rect, Ui, vec2};
use serde_json::json;

use crate::SlideApp;
use crate::thumb_source::{self, DeckThumbs, ThumbKey};

craft::ui::words! {
    /// Words shared by the Sorter, Outline and Notes Page.
    struct SorterWords {
        sorter: plain = "Slide Sorter";
        add_section: plain = "Add Section";
        section_menu: plain = "Section";
        rename_section: plain = "Rename Section…";
        remove_section: plain = "Remove Section";
        // A menu label's `&` marks its mnemonic letter; `&&` is a literal ampersand.
        remove_slides: plain = "Remove Section && Slides";
        move_up: plain = "Move Section Up";
        move_down: plain = "Move Section Down";
        slide: template "deckcraft.sorterSlide" = "Slide {number}";
        transition: template "deckcraft.sorterTransition" = "★ {kind}";
        slide_title: plain = "Slide title";
        slide_text: plain = "Slide text";
        no_title: plain = "This slide has no title placeholder.";
        notes: plain = "Notes";
    }
}

/// Sorter-only state, independent of the document.
#[derive(Debug, Default)]
pub struct State {
    /// Fold keys follow a section's first slide across section moves; empty sections stay open.
    pub collapsed: HashSet<(u64, u32)>,
    /// A section whose title the next pass opens for editing, set by the automation interface.
    pub renaming: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Key {
    Slide(SlideId),
    Section(usize),
}

/// One section's slides, in the section's order, then any slide that belongs to none.
fn groups(doc: &Presentation) -> Vec<(Option<usize>, Vec<usize>)> {
    if doc.sections.is_empty() {
        return vec![(None, (0..doc.slides.len()).collect())];
    }
    let mut seen = vec![false; doc.slides.len()];
    let mut out = Vec::with_capacity(doc.sections.len() + 1);
    for (si, sec) in doc.sections.iter().enumerate() {
        let mut slides = Vec::with_capacity(sec.slides.len());
        for id in &sec.slides {
            if let Some(i) = doc.slide_index(*id)
                && let Some(flag) = seen.get_mut(i)
                && !*flag
            {
                *flag = true;
                slides.push(i);
            }
        }
        out.push((Some(si), slides));
    }
    let rest: Vec<usize> = seen.iter().enumerate().filter(|(_, on)| !**on).map(|(i, _)| i).collect();
    if !rest.is_empty() {
        out.push((None, rest));
    }
    out
}

/// Grid of slides with collapsible, editable and movable sections.
pub fn show(app: &mut SlideApp, ui: &mut Ui) {
    let Some(st) = app.session.active() else { return };
    let (uid, doc, cur) = (st.uid, st.doc.clone(), st.selection.slide);
    let lead = doc.slides.get(cur).map(|slide| Key::Slide(slide.id));
    let anchor = st.selection.range_anchor.map(|(first, _)| Key::Slide(first)).or(lead);
    // No selected slides (a new document) selects the current one.
    let selected =
        if st.selection.slides.is_empty() { lead.into_iter().collect() } else { st.selection.slides.iter().copied().map(Key::Slide).collect() };
    let mut selection = Selection::new(selected, lead, anchor);
    let mut keys = Vec::with_capacity(doc.slides.len());
    let mut heads = Vec::with_capacity(doc.sections.len());
    for (section, slides) in groups(&doc) {
        if let Some(index) = section {
            let section = &doc.sections[index];
            let open = section.slides.first().is_none_or(|id| !app.sorter.collapsed.contains(&(uid, id.0)));
            heads.push(
                // Section names the app gives (`Default Section`) show in the interface language; typed ones match no row.
                TileGroup::new(Key::Section(index), keys.len(), slides.len(), tl!(&section.name).to_owned())
                    .detail(slides.len().to_string())
                    .open(open),
            );
        }
        keys.extend(slides.iter().map(|&index| Key::Slide(doc.slides[index].id)));
    }
    let source = keyed(&keys, |key: &Key| *key);
    let thumbs = thumb_source::thumbnails(ui.ctx());
    let pictures = DeckThumbs::new(doc.clone(), app.ui.grayscale);
    let mut zoom = f64::from(app.ui.sorter_zoom);
    let aspect = (doc.slide_size.width / doc.slide_size.height.max(1.0)) as f32;
    // PLAN: assumed SlideApp::slide_reveal: Option<SlideId> (shell-w11).
    let reveal = app.slide_reveal.take().map(Key::Slide);
    Stack::new().id_salt(("sorter-scope", uid)).command_scope(CommandScope::new("sorter")).fill().show(ui, |ui, cx| {
        let words = cx.words::<SorterWords>();
        cx.publish(EditCommands::SelectAll, CommandState::new().enabled(!keys.is_empty()));
        while let Some((command, fired)) = cx.take_command::<EditCommands>() {
            if command == EditCommands::SelectAll {
                let _ = app.run("edit.selectAll", json!({"scope": "slides"}));
            } else {
                let _ = app.run(&fired.command.id, fired.command.params);
            }
        }
        // The button stands off the window's edge, as production's 24 pt inset row.
        let add = Stack::new().pad(Pad::Roomy).show(ui, |ui, _| Button::new(words.add_section.clone()).show(ui).clicked());
        if add.inner == Some(true) {
            let _ = app.run("section.add", json!({"at": cur}));
        }
        let make_grid = || {
            TileGrid::new(words.sorter.clone())
                .id_salt(("sorter", uid))
                .caption(CaptionPlace::Below)
                .detail_line()
                .groups(&heads)
                .picture_edge(PictureEdge::Framed)
                .group_heads(GroupHeads::Titled)
                .collapsible()
                .can_rename_groups()
                .can_move_groups()
                .reorder(ReorderRule::new())
                .aspect(aspect)
        };
        let mut grid = make_grid()
            .zoom(GridZoom::Bound(Bind::bound(&mut zoom), TileZoom::bounded(0.5, 3.0, 0.1, 1.0)))
            .selection(Bind::given(selection.clone()));
        if let Some(key) = reveal {
            grid = grid.reveal(key);
        }
        let out = grid.show_items(ui, &source, &mut |key, _| {
            let label = match *key {
                Key::Slide(id) => doc.slide_index(id).map(|index| (index + 1).to_string()).unwrap_or_else(|| id.0.to_string()),
                Key::Section(index) => doc.sections.get(index).map(|section| section.name.clone()).unwrap_or_default(),
            };
            let mut tile = Tile::new(label);
            if let Key::Slide(id) = *key
                && let Some(index) = doc.slide_index(id)
            {
                let slide = &doc.slides[index];
                tile = tile.picture(
                    ThumbAspect::from_ratio(aspect),
                    thumb_source::picture(words.slide.fill(&[("number", &(index + 1).to_string())]), ThumbKey::Slide(id), &thumbs, &pictures),
                );
                if let Some(transition) = slide.transition.as_ref().filter(|transition| transition.kind != "none") {
                    // The gallery's name for the transition (Fade, Push), translated; the saved id (`fade`) only for a
                    // kind the gallery doesn't list.
                    let kind = deckcraft_model::anim::TRANSITIONS
                        .iter()
                        .find(|known| known.0 == transition.kind)
                        .map_or(transition.kind.as_str(), |known| tl!(known.1));
                    tile = tile.detail(words.transition.fill(&[("kind", kind)]));
                }
                if slide.hidden {
                    tile = tile.hidden();
                }
            }
            tile
        });
        app.ui.sorter_zoom = zoom as f32;
        let opener = &out.response.response;
        if let Some(index) = app.sorter.renaming.take() {
            craft::ui::contract::request_rename(ui.ctx(), opener.id, &Key::Section(index));
        }
        // PLAN: plan error: panels-w2 must retain pointer GroupMenu requests in CollectionResponse::menu; grid.rs emits them outside the collection menu lifecycle.
        if let Some(request) = &out.response.menu {
            match request.key {
                Key::Slide(id) => crate::thumbs::slide_menu(ui, app, u64::from(id.0), opener, None),
                Key::Section(index) => section_menu(app, ui, index, opener, &words),
            }
        }
        for event in out.response.events {
            match event {
                CollectionEvent::Selection { change, .. } => {
                    selection.apply(change);
                    select_slides(app, &doc, &selection);
                }
                CollectionEvent::Picked { key: Key::Slide(id), .. } => {
                    let _ = app.run("slide.go", json!({"id": id.0}));
                }
                CollectionEvent::Activate(Key::Slide(id)) => {
                    let _ = app.run("slide.go", json!({"id": id.0}));
                    let _ = app.run("view.normal", json!({}));
                }
                CollectionEvent::Reorder(edit) => {
                    if let Some(movement) = edit.value()
                        && let Some(movement) = make_grid().tile_reorder(&source, movement)
                    {
                        // In [hA,A,hB,B,C], A after C has outline to=4 and tile to=2.
                        let ids: Vec<_> = movement
                            .keys
                            .iter()
                            .filter_map(|key| match key {
                                Key::Slide(id) => Some(id.0),
                                Key::Section(_) => None,
                            })
                            .collect();
                        let _ = app.run("slide.move", json!({"ids": ids, "to": movement.to}));
                    }
                }
                _ => {}
            }
        }
        for event in out.events {
            match event {
                GridEvent::GroupOpen { group, open } => {
                    if let Some(Key::Section(index)) = heads.get(group).map(|head| head.key)
                        && let Some(first) = doc.sections[index].slides.first()
                    {
                        if open {
                            app.sorter.collapsed.remove(&(uid, first.0));
                        } else {
                            app.sorter.collapsed.insert((uid, first.0));
                        }
                    }
                }
                GridEvent::GroupRenamed { group, title, .. } => {
                    if let Some(Key::Section(index)) = heads.get(group).map(|head| head.key) {
                        let _ = app.run("section.rename", json!({"index": index, "name": title}));
                    }
                }
                GridEvent::GroupMoved { group, to, .. } => {
                    if let Some(Key::Section(index)) = heads.get(group).map(|head| head.key) {
                        let _ = app.run("section.move", json!({"index": index, "to": to}));
                    }
                }
                _ => {}
            }
        }
    });
}

fn select_slides(app: &mut SlideApp, doc: &Presentation, selection: &Selection<Key>) {
    let selected: HashSet<_> = selection.items.iter().copied().collect();
    let mut ids: Vec<_> = doc.slides.iter().filter(|slide| selected.contains(&Key::Slide(slide.id))).map(|slide| slide.id.0).collect();
    if let Some(Key::Slide(lead)) = selection.lead
        && let Some(at) = ids.iter().position(|id| *id == lead.0)
    {
        ids.remove(at);
        ids.push(lead.0);
    }
    let anchor = match selection.anchor {
        Some(Key::Slide(anchor)) => Some(anchor.0),
        _ => None,
    };
    let _ = app.run("slide.selectSlides", json!({"ids": ids, "add": false, "anchor": anchor}));
}

fn section_menu(app: &mut SlideApp, ui: &mut Ui, index: usize, opener: &egui::Response, words: &SorterWords) {
    let Some(st) = app.session.active() else { return };
    let Some(section) = st.doc.sections.get(index) else { return };
    let (name, current, count) = (section.name.clone(), st.selection.slide, st.doc.sections.len());
    Menu::context(words.section_menu.clone(), opener).id_salt(("sorter-section-menu", index)).show(ui, |ui, _| {
        if MenuItem::new(words.rename_section.clone()).show(ui).ran {
            app.open_dialog("renameSection", json!({"index": index, "name": name}));
        }
        for (label, command, params, enabled) in [
            (words.add_section.clone(), "section.add", json!({"at": current}), true),
            (words.remove_section.clone(), "section.remove", json!({"index": index}), true),
            (words.remove_slides.clone(), "section.remove", json!({"index": index, "slides": true}), true),
            (words.move_up.clone(), "section.move", json!({"index": index, "to": index.saturating_sub(1)}), index > 0),
            (words.move_down.clone(), "section.move", json!({"index": index, "to": index + 1}), index + 1 < count),
        ] {
            MenuItem::command(CommandRef::with_params(command, params)).label(label).enabled(enabled).show(ui);
        }
    });
}

/// Notes Page: a slide and its editable notes on a Letter page.
pub fn notes_page(app: &mut SlideApp, ui: &mut Ui) {
    let Some(st) = app.session.active() else { return };
    let (doc, index, uid) = (st.doc.clone(), st.selection.slide, st.uid);
    let Some(slide) = doc.slides.get(index) else { return };
    let env = Env::of(ui);
    let words = env.words::<SorterWords>();
    let avail = ui.available_rect_before_wrap();
    let room = avail.shrink(env.tokens.space.pad.regular);
    let height = room.height().max(0.0).min(room.width().max(0.0) * 11.0 / 8.5);
    let page = Rect::from_center_size(avail.center(), vec2(height * 8.5 / 11.0, height));
    let k = page.width() / 612.0;
    let paper = (612.0, 792.0);
    let to_screen = |rect: deckcraft_geom::Rect| {
        Rect::from_min_max(page.min + vec2(rect.x0 as f32 * k, rect.y0 as f32 * k), page.min + vec2(rect.x1 as f32 * k, rect.y1 as f32 * k))
    };
    let (slide_box, notes_box) = deckcraft_engine::pdf::notes_frames(&doc, paper);
    let painter = ContentPainterCx::new(ui.painter_at(avail), &env, Ink::OnPanel);
    painter.with_draw(|draw| {
        draw.fill(&PaintShape::Rect(avail, CornerRadius::ZERO), draw.role(|color| color.surface.canvas));
        let [x, y] = env.tokens.elevation.knob.offset;
        draw.fill(&PaintShape::Rect(page.translate(vec2(x, y)), CornerRadius::ZERO), draw.role(|color| color.surface.shadow));
        draw.data_fill(&PaintShape::Rect(page, CornerRadius::ZERO), DataColor::new(Color32::WHITE));
        if let Some(master) = doc.notes_master.as_deref() {
            for piece in deckcraft_engine::pdf::master_text_pieces(&doc, master, paper, index + 1) {
                let size = piece.size as f32 * k;
                let at = page.min + vec2(piece.at.0 as f32 * k, piece.at.1 as f32 * k - size * 0.8);
                let color = DataColor::new(Color32::from_rgba_unmultiplied(piece.color.r, piece.color.g, piece.color.b, piece.color.a));
                let runs = [DocRun::new(piece.text.as_str(), craft::ui::fonts::FontRef::proportional(), size, color)];
                draw.doc(Rect::from_min_max(at, page.max), &DocText::new(&runs));
            }
        }
    });
    let thumbs = thumb_source::thumbnails(ui.ctx());
    let source = DeckThumbs::new(doc.clone(), app.ui.grayscale);
    thumb_source::picture(words.slide.fill(&[("number", &(index + 1).to_string())]), ThumbKey::Slide(slide.id), &thumbs, &source)
        .show_at(ui, to_screen(slide_box));
    painter.with_draw(|draw| {
        draw.stroke(&PaintShape::Rect(to_screen(slide_box), CornerRadius::ZERO), StrokeWidth::Thin, draw.role(|color| color.line.frame));
    });
    let mut edited = crate::notes::to_notes(&slide.notes);
    let out = NotesEditor::new(words.notes.clone(), &mut edited).id_salt(("notes-page", uid, slide.id.0)).zoom(k).show_at(ui, to_screen(notes_box));
    if out.changed {
        let body = crate::notes::apply(&slide.notes, &edited);
        let _ = app.run("slide.notes", json!({"body": body, "index": index, "coalesce": true}));
    }
}

/// Editable slide titles and body text inside the editor's Outline pane. Each paragraph is a line of its own, indented
/// by its level, so the keys of PowerPoint's outline act on the line the caret is in: Enter starts a slide after a
/// title or a line at the same level after a body line, Tab and Shift+Tab move a line a level down or up (a title
/// down into the previous slide's text, a first-level line up into a slide of its own).
pub(crate) fn outline_body(app: &mut SlideApp, ui: &mut Ui, cx: &mut BodyCx<'_>) {
    let Some(st) = app.session.active() else { return };
    let (uid, doc, current) = (st.uid, st.doc.clone(), st.selection.slide);
    let words = cx.words::<SorterWords>();
    let mut outs = Vec::new();
    Stack::new().id_salt(("outline", uid)).surface(SurfaceKind::Panel).pad(Pad::Regular).scroll(Scroll::vertical()).fill().show(ui, |ui, _| {
        for (index, slide) in doc.slides.iter().enumerate() {
            let title = slide.shapes.iter().find(|shape| shape.ph_type().is_some_and(|kind| kind.is_title()));
            // Body placeholders show even when empty (their text can be typed here), other shapes only when they have text.
            let is_body =
                |shape: &deckcraft_model::Shape| matches!(shape.ph_type(), Some(deckcraft_model::PhType::Body | deckcraft_model::PhType::Obj));
            let body: Vec<_> = slide
                .shapes
                .iter()
                .filter(|shape| !shape.ph_type().is_some_and(|kind| kind.is_title() || kind.is_footer_kind()))
                .filter(|shape| is_body(shape) || shape.text.as_ref().is_some_and(|text| !text.is_empty()))
                .collect();
            // PLAN: plan error: Lazy::new has no estimate-free form; the first extent of an unshown row has no framework value.
            let _ = Lazy::new(("outline", uid, slide.id.0), 0.0).show(ui, |ui| {
                Stack::new().fill_width().show(ui, |ui, _| {
                    Row::new().fill_width().show(ui, |ui, _| {
                        Text::new((index + 1).to_string()).shade(Shade::Muted).show(ui);
                        // The slide marker is an outline, in the accent on the current slide.
                        Picture::painter(Label::Empty, ThumbAspect::new(7, 5), |cx, rect| {
                            cx.with_draw(|draw| {
                                let shape = PaintShape::Rect(rect, CornerRadius::ZERO);
                                let ink = if index == current { draw.role(|color| color.accent.solid) } else { draw.role(|color| color.text.muted) };
                                draw.stroke(&shape, StrokeWidth::Thin, ink);
                            });
                        })
                        .size(ControlSize::Sm)
                        .show(ui);
                        // A slide without a title placeholder still shows the title field, as every slide's first line.
                        let text = title.and_then(|title| title.text.as_ref()).map(|text| text.text()).unwrap_or_default();
                        let line =
                            OutlineLine { uid, slide: index, slide_id: slide.id.0, shape: title.map(|title| title.id.0), para: 0, title: true };
                        let label = words.slide_title.clone();
                        outs.push(outline_field(app, ui, line, &text, Some(label.clone()), label, current));
                    });
                    Stack::new().indent(2).fill_width().show(ui, |ui, _| {
                        for shape in &body {
                            let lines = lines_of(shape.text.as_ref());
                            let only = lines.len() == 1;
                            for (para, (level, text)) in lines.into_iter().enumerate() {
                                let line = OutlineLine { uid, slide: index, slide_id: slide.id.0, shape: Some(shape.id.0), para, title: false };
                                // The placeholder marks an empty text, not each empty line of a text.
                                let placeholder = only.then(|| words.slide_text.clone());
                                let row =
                                    Row::new().indent(level).fill_width().id_salt(("outline-line", line.key())).show(ui, |ui, _| {
                                        outline_field(app, ui, line, &text, placeholder.clone(), words.slide_text.clone(), current)
                                    });
                                outs.extend(row.inner);
                            }
                        }
                    });
                });
            });
        }
    });
    for out in outs {
        apply_line(app, ui, out, &words);
    }
}

/// One editable line of the outline: a slide's title, or one paragraph of one of its text shapes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct OutlineLine {
    /// The document.
    uid: u64,
    /// The slide's place when the line was drawn, and its id.
    slide: usize,
    slide_id: u32,
    /// The shape the text sets; `None` for the title of a slide without a title placeholder.
    shape: Option<u32>,
    /// The paragraph of the shape's text (0 for a title).
    para: usize,
    title: bool,
}

impl OutlineLine {
    /// What names the line across passes: its document, slide, shape and paragraph.
    fn key(self) -> (u64, u32, Option<u32>, usize, bool) {
        (self.uid, self.slide_id, self.shape, self.para, self.title)
    }
}

/// The line that takes the caret when it is next drawn, and where the caret goes in it (a byte offset).
#[derive(Clone, Copy, Debug)]
struct FocusLine {
    key: (u64, u32, Option<u32>, usize, bool),
    caret: usize,
    /// Passes left to settle the caret: the focus arrives a pass after the request, and a field taking the focus
    /// puts the caret at its end, so the request stands until the line has the focus with the caret in place.
    passes: u8,
}

/// What a line's field reported in a pass.
struct LineOut {
    line: OutlineLine,
    /// The text the field held: its commit, or the draft a key acted on.
    text: String,
    /// The text before the pass, which a commit is compared with.
    shown: String,
    committed: bool,
    /// The caret's byte offset in `text`.
    caret: usize,
    key: Option<LineKey>,
}

/// A key the outline acts on, which the field kept instead of moving the focus or breaking the line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LineKey {
    Enter,
    Tab,
    ShiftTab,
    /// Backspace in an empty line.
    Backspace,
}

fn pending_focus_id(uid: u64) -> egui::Id {
    egui::Id::unique(("outline-focus", uid))
}

fn active_line_id(uid: u64) -> egui::Id {
    egui::Id::unique(("outline-active", uid))
}

/// Ask the outline to put the caret in `key` at byte `caret` when that line is next drawn.
fn request_focus(ui: &Ui, key: (u64, u32, Option<u32>, usize, bool), caret: usize) {
    ui.data_mut(|data| data.insert_temp(pending_focus_id(key.0), FocusLine { key, caret, passes: 6 }));
}

/// A slide's title or one paragraph line. Titles are single lines in a larger role than the body text, whose
/// paragraphs wrap at the pane's width. Both are set as running text, with no field box until they take focus. The
/// field keeps Enter, Tab and Shift+Tab (and reports Backspace in an empty body line) for the outline to act on: as a
/// plain field Tab moved the focus to the next field and Enter only ended the edit.
fn outline_field(
    app: &mut SlideApp,
    ui: &mut Ui,
    line: OutlineLine,
    text: &str,
    placeholder: Option<Label>,
    label: Label,
    current: usize,
) -> LineOut {
    let key = line.key();
    let pending = ui.data(|data| data.get_temp::<FocusLine>(pending_focus_id(line.uid))).filter(|focus| focus.key == key);
    let caret_id = egui::Id::unique(("outline-caret", key));
    // The caret is bound only on the line being typed in and on one about to take the caret: a bound caret is placed
    // and scrolled into view, which every line of the outline asking for at once would fight over.
    let active = ui.data(|data| data.get_temp::<(u64, u32, Option<u32>, usize, bool)>(active_line_id(line.uid))) == Some(key);
    let mut at = pending.map_or_else(|| ui.data(|data| data.get_temp::<usize>(caret_id)).unwrap_or(text.len()), |focus| focus.caret);
    let mut field = TextField::new(label, Bind::given(text.to_owned()))
        .id_salt(("outline-field", key))
        .look(FieldLook::Inline)
        .sizing(Sizing::FillWidth)
        .submits()
        .tab_reports();
    if let Some(placeholder) = placeholder {
        field = field.placeholder(placeholder);
    }
    field = if line.title { field.role(TypeRole::BodyLarge) } else { field.wraps().submit_key(SubmitKey::Enter).reports_empty_backspace() };
    if pending.is_some() {
        field = field.request_focus(FocusRequest::Take);
    }
    let out = if active || pending.is_some() { field.caret(Bind::bound(&mut at)).show(ui) } else { field.show(ui) };
    let caret = out.caret.unwrap_or(at);
    // The focus is on the field's stop (its text part holds the key focus inside it), which the egui response of the
    // component does not report.
    let focused = craft::ui::runtime::focus::is_focused(ui.ctx(), out.response.id);
    if let Some(mut focus) = pending {
        focus.passes = focus.passes.saturating_sub(1);
        // Settled once the line held the focus in the pass before too (`active`): in the pass the focus arrives the field
        // reports the bound caret and only then puts its own at the end.
        let settled = active && focused && out.caret == Some(focus.caret.min(text.len()));
        ui.data_mut(|data| {
            if settled || focus.passes == 0 {
                data.remove::<FocusLine>(pending_focus_id(line.uid));
            } else {
                data.insert_temp(pending_focus_id(line.uid), focus);
            }
        });
    }
    if focused {
        ui.data_mut(|data| {
            data.insert_temp(active_line_id(line.uid), key);
            data.insert_temp(caret_id, caret);
        });
    } else if active {
        ui.data_mut(|data| data.remove::<(u64, u32, Option<u32>, usize, bool)>(active_line_id(line.uid)));
    }
    // The slide being typed in becomes the current one, however the line got the caret.
    if focused && !active && current != line.slide {
        let _ = app.run("slide.go", json!({"index": line.slide}));
    }
    let committed = out.events.committed().cloned();
    let draft = out.shown.as_ref().and_then(craft::behavior::Mixed::same).map(|text| text.as_ref().clone());
    let key = if out.submitted {
        Some(LineKey::Enter)
    } else if let Some(forward) = out.tab {
        // The report says which key it was: Shift+Tab is never read as a plain Tab, which would demote the line it
        // should promote.
        Some(if forward { LineKey::Tab } else { LineKey::ShiftTab })
    } else if out.empty_backspace {
        Some(LineKey::Backspace)
    } else {
        None
    };
    let text_now = committed.clone().or(draft).unwrap_or_else(|| text.to_owned());
    LineOut { line, caret: caret.min(text_now.len()), text: text_now, shown: text.to_owned(), committed: committed.is_some(), key }
}

/// The paragraphs of a text as (level, text) lines; an empty text is one empty line to type in.
fn lines_of(body: Option<&deckcraft_model::text::TextBody>) -> Vec<(u8, String)> {
    let lines: Vec<(u8, String)> = body.map(|body| body.paragraphs.iter().map(|p| (p.level, p.text())).collect()).unwrap_or_default();
    if lines.is_empty() { vec![(0, String::new())] } else { lines }
}

/// The lines as `text.set` takes them with `outline`: a leading tab per level.
fn join_lines(lines: &[(u8, String)]) -> String {
    lines.iter().map(|(level, text)| format!("{}{text}", "\t".repeat(usize::from(*level)))).collect::<Vec<_>>().join("\n")
}

/// The current lines of shape `shape` on slide `slide`.
fn shape_lines(app: &SlideApp, slide: usize, shape: u32) -> Option<Vec<(u8, String)>> {
    let doc = &app.session.active()?.doc;
    let found = doc.slides.get(slide)?.shapes.iter().find(|x| x.id.0 == shape)?;
    Some(lines_of(found.text.as_ref()))
}

/// `text.set` on shape `id` of slide `slide`. `text.set` acts on the current slide, and a line of the outline can have
/// the caret while another slide is current (focus given without a click, a slide chosen elsewhere): the text went to
/// the current slide, failed with "no such shape" and the line was lost.
fn set_outline_text(app: &mut SlideApp, slide: usize, id: u32, text: &str, outline: bool) {
    if app.session.active().is_some_and(|d| d.selection.slide != slide) {
        let _ = app.run("slide.go", json!({"index": slide}));
    }
    let mut p = json!({"id": id, "text": text});
    if outline {
        p["outline"] = json!(true);
    }
    let _ = app.run("text.set", p);
}

/// Splits `text` at byte `caret` (at or before a character boundary).
fn split_at_caret(text: &str, caret: usize) -> (String, String) {
    let mut at = caret.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    (text[..at].to_owned(), text[at..].to_owned())
}

/// Acts on what a line reported: its committed text, and the outline keys.
fn apply_line(app: &mut SlideApp, ui: &Ui, out: LineOut, words: &SorterWords) {
    let LineOut { line, text, shown, committed, caret, key } = out;
    if line.title {
        match key {
            Some(LineKey::Enter) => {
                // Enter splits the title at the caret, as PowerPoint's outline does: the text after the caret becomes
                // the title of a new slide right after this one, with the caret at its start.
                let (head, rest) = split_at_caret(&text, caret);
                if let Some(id) = line.shape
                    && head != shown
                {
                    set_outline_text(app, line.slide, id, &head, false);
                }
                if let Ok(r) = app.run("slide.new", json!({"at": line.slide + 1, "layout": "titleAndContent", "title": rest}))
                    && let Some(id) = r.get("id").and_then(serde_json::Value::as_u64).and_then(|id| u32::try_from(id).ok())
                {
                    request_focus(ui, (line.uid, id, new_title_shape(app, id), 0, true), 0);
                }
            }
            Some(LineKey::Tab) if line.slide > 0 => {
                // The caret follows the line into the previous slide's text, as in PowerPoint; the title's field goes
                // away with its slide.
                if let Some((key, caret)) = demote_slide(app, line, &text) {
                    request_focus(ui, key, caret);
                }
            }
            // Shift+Tab on a title does nothing: a slide is already the top level.
            Some(LineKey::Tab | LineKey::ShiftTab | LineKey::Backspace) | None => {
                if (committed || key.is_some()) && text != shown {
                    match line.shape {
                        Some(id) => set_outline_text(app, line.slide, id, &text, false),
                        None => app.set_status(words.no_title.as_str().to_owned()),
                    }
                }
            }
        }
        return;
    }
    let Some(shape) = line.shape else { return };
    let Some(mut lines) = shape_lines(app, line.slide, shape) else { return };
    let para = line.para.min(lines.len().saturating_sub(1));
    let level = lines.get(para).map_or(0, |l| l.0);
    // A line holding a line break (pasted text) is several paragraphs at its level.
    let mut typed: Vec<(u8, String)> = text.split('\n').map(|part| (level, part.to_owned())).collect();
    let typed_first = typed.first().map(|l| l.1.clone()).unwrap_or_default();
    match key {
        None => {
            if committed && text != shown {
                lines.splice(para..=para, typed);
                set_outline_text(app, line.slide, shape, &join_lines(&lines), true);
            }
        }
        Some(LineKey::Enter) => {
            // Enter starts a line at the same level after this one, with the text after the caret.
            let (head, rest) = split_at_caret(&typed_first, caret);
            typed[0].1 = head;
            let next = para + typed.len();
            lines.splice(para..=para, typed);
            lines.insert(next, (level, rest));
            set_outline_text(app, line.slide, shape, &join_lines(&lines), true);
            request_focus(ui, (line.uid, line.slide_id, Some(shape), next, false), 0);
        }
        Some(LineKey::Tab) => {
            typed[0].0 = level.saturating_add(1).min(8);
            lines.splice(para..=para, typed);
            set_outline_text(app, line.slide, shape, &join_lines(&lines), true);
            // The line keeps the caret where it was.
            request_focus(ui, line.key(), caret);
        }
        Some(LineKey::ShiftTab) if level > 0 => {
            typed[0].0 = level - 1;
            lines.splice(para..=para, typed);
            set_outline_text(app, line.slide, shape, &join_lines(&lines), true);
            request_focus(ui, line.key(), caret);
        }
        Some(LineKey::ShiftTab) => {
            // Shift+Tab on a first-level line makes it the title of a new slide after this one, with the lines after
            // it (a level up) as its text, as in PowerPoint's outline.
            lines.splice(para..=para, typed);
            let rest = lines.split_off(para);
            let title = rest.first().map(|l| l.1.clone()).unwrap_or_default();
            let body: Vec<(u8, String)> = rest.into_iter().skip(1).map(|(level, text)| (level.saturating_sub(1), text)).collect();
            set_outline_text(app, line.slide, shape, &join_lines(&lines), true);
            if let Ok(r) = app.run("slide.new", json!({"at": line.slide + 1, "layout": "titleAndContent", "title": title, "body": join_lines(&body)}))
                && let Some(id) = r.get("id").and_then(serde_json::Value::as_u64).and_then(|id| u32::try_from(id).ok())
            {
                request_focus(ui, (line.uid, id, new_title_shape(app, id), 0, true), caret);
            }
        }
        Some(LineKey::Backspace) => {
            // Backspace in an empty line removes it and goes on at the end of the line before.
            if para > 0 && lines.get(para).is_some_and(|l| l.1.is_empty()) {
                lines.remove(para);
                let end = lines.get(para - 1).map_or(0, |l| l.1.len());
                set_outline_text(app, line.slide, shape, &join_lines(&lines), true);
                request_focus(ui, (line.uid, line.slide_id, Some(shape), para - 1, false), end);
            }
        }
    }
}

/// The title placeholder of slide `id`.
fn new_title_shape(app: &SlideApp, id: u32) -> Option<u32> {
    let doc = &app.session.active()?.doc;
    let slide = doc.slides.iter().find(|slide| slide.id.0 == id)?;
    slide.shapes.iter().find(|x| x.ph_type().is_some_and(|k| k.is_title())).map(|x| x.id.0)
}

/// Tab on the title of `line`'s slide: the slide becomes text at the end of the previous slide's body (its title as a
/// first-level line, its text one level deeper) and is deleted. Returns the line of that body the title became and
/// where it ends, for the caret to go on typing there.
fn demote_slide(app: &mut SlideApp, line: OutlineLine, title: &str) -> Option<((u64, u32, Option<u32>, usize, bool), usize)> {
    let doc = app.session.active().map(|d| d.doc.clone())?;
    let i = line.slide;
    let (prev, this) = (doc.slides.get(i.checked_sub(1)?)?, doc.slides.get(i)?);
    let body_of = |s: &deckcraft_model::Slide| {
        s.shapes
            .iter()
            .find(|x| matches!(x.ph_type(), Some(deckcraft_model::PhType::Body | deckcraft_model::PhType::Obj)))
            .map(|x| (x.id.0, lines_of(x.text.as_ref()).into_iter().filter(|l| !l.1.is_empty()).collect::<Vec<_>>()))
    };
    let (prev_body, mut lines) = body_of(prev)?;
    let at = lines.len();
    lines.push((0, title.to_owned()));
    if let Some((_, own)) = body_of(this) {
        lines.extend(own.into_iter().map(|(level, text)| (level.saturating_add(1).min(8), text)));
    }
    set_outline_text(app, i - 1, prev_body, &join_lines(&lines), true);
    let _ = app.run("slide.delete", json!({"index": i}));
    Some(((line.uid, prev.id.0, Some(prev_body), at, false), title.len()))
}

#[cfg(test)]
pub(crate) mod ui_tests;
