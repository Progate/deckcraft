use super::galleries::{Fl, kurbo_flatten, layout_gallery, shapes_gallery};
use super::view::zoom_menu;
use super::{Icon, SlideApp, states};
use craft::keymap::CommandRef;
use craft::menu::ribbon::{RibbonGroup, RibbonRow};
use craft::pages::ui::TableSizePicker;
use craft::ui::buttons::{Arrangement, Button, SplitButton, SplitMenu};
use craft::ui::contract::{Bind, BodyCx, Entry, MemoKey, MemoProps, Props as _, Show as _, ShowContainer as _, TooltipSpec, Trigger};
use craft::ui::display::Divider;
use craft::ui::menu::{Menu, MenuItem};
use craft::ui::pickers::{IconPicker, IconPickerGroup, IconPickerGroups, IconPickerItem, IconPickerSearch};
use craft::ui::popover::Popover;
use craft::ui::primitives::{Glyph, IconSpec};
use craft::ui::runtime::access::PopupKind;
use craft::ui::runtime::commands;
use craft::ui::style::UiTokens;
use deckcraft_engine::ToolKind;
use egui::{Color32, Rect, Ui, pos2};
use serde_json::json;
use std::sync::OnceLock;

fn photo_album_button(app: &mut SlideApp, ui: &mut Ui) {
    let entries = [
        Entry::new("insert.photoAlbum", tl!("New Photo Album…")).enabled(commands::resolve(ui.ctx(), "insert.photoAlbum").enabled),
        Entry::new("insert.photoAlbumEdit", tl!("Edit Photo Album…")).enabled(commands::resolve(ui.ctx(), "insert.photoAlbumEdit").enabled),
    ];
    let picked = SplitButton::command("insert.photoAlbum", SplitMenu::Entries(&entries))
        .label(tl!("Photo Album"))
        .icon(Icon::Picture.id())
        .arrangement(Arrangement::Stacked)
        .arrow_label(tl!("Photo Album options"))
        .show(ui);
    if let Some(id) = picked.chosen {
        let _ = app.run(id, json!({}));
    }
}

/// Opens the groups for inserting slide content.
pub(crate) fn insert(app: &mut SlideApp, row: &mut RibbonRow<'_>) {
    row.group(RibbonGroup::new("slides", tl!("Slides"), Icon::NewSlide.id().into()), |ui| {
        SplitButton::<()>::command("slide.new", SplitMenu::Body(Box::new(|ui, cx| layout_gallery(app, ui, cx, "slide.new"))))
            .icon(Icon::NewSlide.id())
            .arrangement(Arrangement::Stacked)
            .arrow_label(crate::i18n::fmt(tl!("{name} options"), &[("name", crate::i18n::t_flat("New Slide").as_str())]))
            .show(ui);
    });
    row.group(RibbonGroup::new("tables", tl!("Tables"), Icon::Table.id().into()), |ui| {
        let button = Button::new(tl!("Table"))
            .icon(Icon::Table.id())
            .arrangement(Arrangement::Stacked)
            .enabled(commands::resolve(ui.ctx(), "insert.table").enabled)
            .show(ui);
        Menu::new(crate::i18n::fmt(tl!("{name} options"), &[("name", tl!("Table"))])).opened_by(&button.response, Trigger::Click).show(
            ui,
            |ui, cx| {
                if let Some((rows, columns)) = TableSizePicker::new(tl!("Insert Table")).show(ui).picked {
                    let _ = app.run("insert.table", json!({"rows": rows, "cols": columns}));
                    cx.request_close();
                }
                Divider::horizontal().show(ui);
                if MenuItem::new(tl!("Insert Table…")).show(ui).ran {
                    app.open_dialog("table", json!({}));
                    cx.request_close();
                }
                MenuItem::command(states::tool_ref(&ToolKind::Shape { preset: deckcraft_engine::tools::DRAW_TABLE.into() }, false))
                    .label(tl!("Draw Table"))
                    .show(ui);
            },
        );
    });
    row.group(RibbonGroup::new("pictures", tl!("Images"), Icon::Picture.id().into()), |ui| {
        Button::command("app.insertPictureDialog").label(tl!("Pictures")).icon(Icon::Picture.id()).arrangement(Arrangement::Stacked).show(ui);
        photo_album_button(app, ui);
        Button::new(tl!("Screenshot"))
            .icon(Icon::Screenshot.id())
            .arrangement(Arrangement::Stacked)
            .enabled(false)
            .tooltip(TooltipSpec::new(tl!("Screenshot")).disabled_text(tl!("Screenshot (not available yet)")))
            .show(ui);
    });
    row.group(RibbonGroup::new("illustrations", tl!("Illustrations"), Icon::Shapes.id().into()), |ui| {
        let shapes = Button::new(tl!("Shapes"))
            .icon(Icon::Shapes.id())
            .arrangement(Arrangement::Stacked)
            .enabled(commands::resolve(ui.ctx(), "shape.insert").enabled)
            .popup(PopupKind::Menu)
            .show(ui);
        Menu::new(tl!("Shapes")).opened_by(&shapes.response, Trigger::Click).show(ui, |ui, cx| {
            if let Some(preset) = shapes_gallery(ui, cx) {
                let tool = states::tool_ref(&ToolKind::Shape { preset: preset.into() }, false);
                let _ = app.run(&tool.id, tool.params);
                cx.request_close();
            }
        });
        let icons = Button::new(tl!("Icons"))
            .icon(Icon::Icons.id())
            .arrangement(Arrangement::Stacked)
            .enabled(commands::resolve(ui.ctx(), "insert.icon").enabled)
            .popup(PopupKind::Dialog)
            .show(ui);
        Popover::new(tl!("Icons"), Bind::kept()).overlay(|overlay| overlay.opened_by(&icons.response, Trigger::Click)).show(ui, |ui, cx| {
            icons_popup(app, ui, cx);
        });
        Button::command(CommandRef::with_params("app.dialog", json!({"id": "smartart"})))
            .label(tl!("Diagram"))
            .icon(Icon::SmartArt.id())
            .arrangement(Arrangement::Stacked)
            .show(ui);
        let chart = Button::new(tl!("Chart"))
            .icon(Icon::Chart.id())
            .arrangement(Arrangement::Stacked)
            .enabled(commands::resolve(ui.ctx(), "insert.chart").enabled)
            .popup(PopupKind::Menu)
            .show(ui);
        let entries: Vec<_> = chart_menu_types()
            .into_iter()
            .map(|kind| match kind {
                Some(kind) => Entry::new(format!("{kind:?}"), crate::i18n::tc("chart", kind.label())),
                None => Entry::separator(),
            })
            .collect();
        if let Some(kind) = Menu::new(tl!("Chart types")).opened_by(&chart.response, Trigger::Click).pick(ui, &entries).picked {
            // The new chart's title is in the interface language, as PowerPoint writes it.
            let _ = app.run("insert.chart", json!({"type": kind, "title": tl!("Chart Title")}));
        }
    });
    row.group(RibbonGroup::new("links", tl!("Links"), Icon::Link.id().into()), |ui| {
        let zoom = Button::new(tl!("Zoom"))
            .icon(Icon::Zoom.id())
            .arrangement(Arrangement::Stacked)
            .enabled(commands::resolve(ui.ctx(), "insert.zoom").enabled)
            .popup(PopupKind::Dialog)
            .show(ui);
        Popover::new(tl!("Zoom destinations"), Bind::kept()).overlay(|overlay| overlay.opened_by(&zoom.response, Trigger::Click)).show(
            ui,
            |ui, cx| {
                zoom_menu(app, ui, cx);
            },
        );
        Button::command(CommandRef::with_params("app.dialog", json!({"id": "hyperlink"})))
            .label(tl!("Link"))
            .icon(Icon::Link.id())
            .arrangement(Arrangement::Stacked)
            .show(ui);
        let action = Button::new(tl!("Action"))
            .icon(Icon::Action.id())
            .arrangement(Arrangement::Stacked)
            .enabled(commands::resolve(ui.ctx(), "insert.actionButton").enabled)
            .popup(PopupKind::Menu)
            .show(ui);
        Menu::new(crate::i18n::fmt(tl!("{name} options"), &[("name", tl!("Action"))])).opened_by(&action.response, Trigger::Click).show(
            ui,
            |ui, cx| {
                for kind in ["back", "forward", "beginning", "end", "home", "information", "return", "movie", "document", "sound", "help", "custom"] {
                    MenuItem::command(CommandRef::with_params("insert.actionButton", json!({"kind": kind})))
                        .label(crate::i18n::fmt(tl!("Action Button: {kind}"), &[("kind", kind)]))
                        .show(ui);
                }
                Divider::horizontal().show(ui);
                let has_selection = app.session.active().is_some_and(|s| !s.selection.shapes.is_empty());
                if MenuItem::new(tl!("Action Settings…")).enabled(has_selection).show(ui).ran {
                    app.open_dialog("action", json!({}));
                    cx.request_close();
                }
            },
        );
    });
    row.group(RibbonGroup::new("comments", tl!("Comments"), Icon::Comment.id().into()), |ui| {
        Button::command(CommandRef::with_params("app.dialog", json!({"id": "comment"})))
            .label(tl!("Comment"))
            .icon(Icon::Comment.id())
            .arrangement(Arrangement::Stacked)
            .show(ui);
    });
    row.group(RibbonGroup::new("text", tl!("Text"), Icon::TextBox.id().into()), |ui| {
        Button::command("insert.textBox").icon(Icon::TextBox.id()).arrangement(Arrangement::Stacked).show(ui);
        Button::command(CommandRef::with_params("app.dialog", json!({"id": "headerFooter"})))
            .label(crate::i18n::t_flat("Header & Footer"))
            .icon(Icon::HeaderFooter.id())
            .arrangement(Arrangement::Stacked)
            .show(ui);
        let decorative = Button::new(tl!("Decorative Text"))
            .icon(Icon::WordArt.id())
            .arrangement(Arrangement::Stacked)
            .enabled(commands::resolve(ui.ctx(), "insert.wordArt").enabled)
            .show(ui);
        Menu::new(tl!("Decorative Text styles"))
            .opened_by(&decorative.response, Trigger::Click)
            .show(ui, |ui, cx| word_art_gallery(app, ui, cx, "insert.wordArt"));
        Button::command("insert.dateTime").icon(Icon::DateTime.id()).arrangement(Arrangement::Stacked).show(ui);
        Button::command("insert.slideNumber").icon(Icon::SlideNumber.id()).arrangement(Arrangement::Stacked).show(ui);
    });
    row.group(RibbonGroup::new("symbols", tl!("Symbols"), Icon::Symbol.id().into()), |ui| {
        for (id, icon, label) in [("equation", Icon::Equation, "Equation"), ("symbol", Icon::Symbol, "Symbol")] {
            Button::command(CommandRef::with_params("app.dialog", json!({"id": id})))
                .label(tl!(label))
                .icon(icon.id())
                .arrangement(Arrangement::Stacked)
                .show(ui);
        }
    });
    row.group(RibbonGroup::new("media", tl!("Media"), Icon::Video.id().into()), |ui| {
        Button::command("app.insertVideoDialog").label(tl!("Video")).icon(Icon::Video.id()).arrangement(Arrangement::Stacked).show(ui);
        Button::command("app.insertAudioDialog").label(tl!("Audio")).icon(Icon::Audio.id()).arrangement(Arrangement::Stacked).show(ui);
    });
}

/// Decorative text (WordArt) styles as a gallery of sample tiles, as PowerPoint's WordArt gallery
/// shows them, in `WORD_ART_STYLES` order from the top left. Each tile is named as PowerPoint names
/// the style (「塗りつぶし: 黒、文字色 1; 影」), in its tooltip and for screen readers. A picked tile runs
/// `cmd` (`insert.wordArt`, or `format.wordArtStyle` on Shape Format) with its `style`.
pub(super) fn word_art_gallery(app: &mut SlideApp, ui: &mut Ui, cx: &mut BodyCx<'_>, cmd: &str) {
    use craft::ui::contract::{ActivateOn, CollectionEvent, SelectMode, ShowCollection as _};
    use craft::ui::list::{ThumbAspect, ThumbSize};
    use craft::ui::primitives::{HAlign, PaintShape, StrokeWidth, TextRun};
    use craft::ui::style::{DataColor, TypeRole};
    use craft::ui::tile_grid::{CaptionPlace, Tile, TileGrid};
    use deckcraft_engine::cmd::insert::{WORD_ART_STYLES, apply_word_art_style};
    use deckcraft_model::Fill;

    let sc = app.color_scheme();
    let solid = |fill: Option<&Fill>| match fill {
        Some(Fill::Solid { color }) => Some(crate::theme::to_color32(color.resolve(&sc, None))),
        _ => None,
    };
    // Each tile draws its "A" from the run formatting the style applies, so the samples follow the
    // theme's colours and can't drift from what the command inserts.
    let looks: Vec<(Color32, Option<Color32>, bool)> = (0..WORD_ART_STYLES.len())
        .map(|style| {
            let mut run = deckcraft_model::text::RunProps::default();
            apply_word_art_style(&mut run, style);
            let fill = solid(run.fill.as_ref()).unwrap_or(Color32::BLACK);
            let outline = run.outline.as_ref().and_then(|line| solid(line.fill.as_ref()));
            (fill, outline, run.shadow.is_some())
        })
        .collect();
    let styles: Vec<usize> = (0..WORD_ART_STYLES.len()).collect();
    let source = craft::behavior::keyed(&styles, |style| *style);
    let out = TileGrid::new(tl!("Decorative Text styles"))
        .natural_height(true)
        .card_columns(3)
        .thumb_size(ThumbSize::Large)
        .aspect(1.0)
        .caption(CaptionPlace::None)
        .select(SelectMode::Single)
        .activate(ActivateOn::Click)
        .slow_click_rename(false)
        .show_items(ui, &source, &mut |style, _| {
            let (fill, outline, shadow) = looks[*style];
            let name = crate::i18n::t(WORD_ART_STYLES[*style]).to_owned();
            Tile::new(name.clone()).tooltip(name).thumb(ThumbAspect::new(1, 1), move |cx, rect| {
                // White letters need a darker ground to show.
                let ground = if fill.r() > 230 && fill.g() > 230 && fill.b() > 230 { Color32::from_gray(200) } else { Color32::WHITE };
                let letter = |color: Color32| TextRun::new("A").role(TypeRole::Display).align(HAlign::Center).data_color(DataColor::new(color));
                cx.with_draw(|draw| {
                    draw.data_fill(&PaintShape::Rect(rect, egui::CornerRadius::ZERO), DataColor::new(ground));
                    draw.stroke(&PaintShape::Rect(rect, egui::CornerRadius::ZERO), StrokeWidth::Thin, DataColor::new(Color32::from_gray(180)));
                    if shadow {
                        let r = rect.translate(egui::vec2(1.5, 1.5));
                        draw.text_on_centre_line(r, &letter(Color32::from_black_alpha(90)));
                    }
                    if let Some(line) = outline {
                        for d in [egui::vec2(-1.0, 0.0), egui::vec2(1.0, 0.0), egui::vec2(0.0, -1.0), egui::vec2(0.0, 1.0)] {
                            let r = rect.translate(d);
                            draw.text_on_centre_line(r, &letter(line));
                        }
                    }
                    draw.text_on_centre_line(rect, &letter(fill));
                });
            })
        });
    let picked = out.response.events.iter().find_map(|event| match event {
        CollectionEvent::Activate(style) => Some(*style),
        _ => None,
    });
    if let Some(style) = picked {
        let _ = app.run(cmd, json!({"style": style}));
        cx.request_close();
    }
}

fn icons_popup(app: &mut SlideApp, ui: &mut Ui, cx: &mut BodyCx<'_>) {
    static GLYPHS: OnceLock<Vec<IconGlyph>> = OnceLock::new();
    let glyphs = GLYPHS.get_or_init(|| deckcraft_engine::icons::icons().iter().map(|icon| IconGlyph { name: icon.name }).collect());
    let mut groups: Vec<IconPickerGroup<&'static str>> = Vec::new();
    for (icon, glyph) in deckcraft_engine::icons::icons().iter().zip(glyphs) {
        let at = match groups.iter().position(|group| group.name == icon.category) {
            Some(at) => at,
            None => {
                groups.push(IconPickerGroup::new(icon.category, Vec::new()));
                groups.len() - 1
            }
        };
        groups[at].items.push(IconPickerItem::new(icon.name, icon.label).keywords(vec![icon.label.to_lowercase()]).icon(IconSpec::glyph(glyph)));
    }
    // The library scrolls its own rows under the search field, showing as many rows as production's 420-point list.
    if let Some(name) = IconPicker::new(tl!("Icons"), Bind::given(None), &groups)
        .group_display(IconPickerGroups::FlatWhileSearching)
        .search(IconPickerSearch::KeepsQuery)
        .empty(tl!("No icons match."))
        .max_rows(12)
        .columns(9)
        .show(ui)
        .picked
    {
        let _ = app.run("insert.icon", json!({"name": name}));
        cx.request_close();
    }
}

struct IconGlyph {
    name: &'static str,
}

impl MemoProps for IconGlyph {
    fn key(&self, key: &mut MemoKey) {
        key.feed_hash(&self.name);
    }
}

impl Glyph for IconGlyph {
    fn paint(&self, painter: &egui::Painter, _tokens: &UiTokens, rect: Rect, color: Color32, _mirrored: bool) {
        let Some(icon) = deckcraft_engine::icons::find(self.name) else { return };
        let Some(outline) = deckcraft_engine::icons::outline(self.name) else { return };
        let mut path = outline.clone();
        let view = deckcraft_engine::icons::VIEW;
        path.apply_affine(deckcraft_geom::Affine::scale_non_uniform(rect.width().max(1.0) as f64 / view, rect.height().max(1.0) as f64 / view));
        let width = (rect.width() * icon.stroke as f32 / view as f32).clamp(1.0, 3.5);
        let stroke_path = |points: Vec<egui::Pos2>, closed: bool| {
            if points.len() > 1 {
                if !closed {
                    painter.circle_filled(points[0], width / 2.0, color);
                    painter.circle_filled(points[points.len() - 1], width / 2.0, color);
                }
                painter.add(egui::Shape::Path(egui::epaint::PathShape {
                    points,
                    closed,
                    fill: Color32::TRANSPARENT,
                    stroke: egui::epaint::PathStroke::new(width, color),
                }));
            }
        };
        let mut points = Vec::new();
        kurbo_flatten(&path, |element| match element {
            Fl::Move(x, y) => {
                stroke_path(std::mem::take(&mut points), false);
                points.push(pos2(rect.min.x + x as f32, rect.min.y + y as f32));
            }
            Fl::Line(x, y) => points.push(pos2(rect.min.x + x as f32, rect.min.y + y as f32)),
            Fl::Close => stroke_path(std::mem::take(&mut points), true),
        });
        stroke_path(points, false);
    }
}

/// The chart types in the Insert Chart and Change Chart Type menus: the main ones, a separator
/// (`None`), then the Office 2016 types not already listed.
pub(super) fn chart_menu_types() -> Vec<Option<deckcraft_model::chart::ChartType>> {
    use deckcraft_model::chart::ChartType;
    let mut v: Vec<Option<ChartType>> = ChartType::MAIN.iter().copied().map(Some).collect();
    v.push(None);
    v.extend(ChartType::OFFICE_2016.iter().copied().filter(|k| !ChartType::MAIN.contains(k)).map(Some));
    v
}

#[cfg(test)]
mod word_art_tests {
    use deckcraft_engine::cmd::insert::WORD_ART_STYLES;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable as _;
    use serde_json::json;

    use crate::Services;

    /// QA ppt-l3-columns: Insert › WordArt opens a gallery of sample tiles named as PowerPoint names
    /// them, its first style top left; picking「塗りつぶし: 黒、文字色 1; 影」inserts WordArt in it.
    #[test]
    fn the_gallerys_first_tile_inserts_the_first_style() {
        let mut session = deckcraft_engine::Session::with_new();
        session.execute("slide.new", &json!({"layout": "blank"})).unwrap();
        let mut h = crate::test_harness::harness_with(session, Services::default(), Harness::builder().with_size(egui::vec2(1600.0, 900.0)), |_| {});
        h.state_mut().ui.tab = "Insert".into();
        h.run_steps(3);
        h.get_by_label("Decorative Text").click();
        h.run_steps(3);
        let rects: Vec<egui::Rect> = WORD_ART_STYLES.iter().map(|name| h.get_by_label_contains(name).rect()).collect();
        assert!(
            rects.iter().skip(1).all(|r| r.min.x >= rects[0].min.x - 0.5 && r.min.y >= rects[0].min.y - 0.5),
            "the first style is top left: {rects:?}"
        );
        assert!(rects.iter().any(|r| r.min.y >= rects[0].max.y - 0.5), "the styles are a grid, not one row: {rects:?}");
        h.get_by_label_contains(WORD_ART_STYLES[0]).click();
        h.run_steps(3);
        let st = h.state().session.active().unwrap();
        let id = *st.selection.shapes.first().expect("the WordArt is selected");
        let shape = st.shape(id).unwrap();
        let body = shape.text.as_ref().expect("WordArt has text");
        let run = body.paragraphs.iter().flat_map(|p| p.runs.iter()).next().expect("WordArt has a run");
        let mut style0 = run.props.clone();
        deckcraft_engine::cmd::insert::apply_word_art_style(&mut style0, 0);
        assert_eq!(run.props, style0, "the inserted text has the first style");
        let mut style1 = run.props.clone();
        deckcraft_engine::cmd::insert::apply_word_art_style(&mut style1, 1);
        assert_ne!(run.props, style1);
    }
}
