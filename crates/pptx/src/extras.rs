//! What DeckCraft keeps in a PPTX beyond what `craft-pptx` models: Mark as Final and the password
//! to modify (see [`crate::protect`]), the view the file was saved in (`lastView`), ink read back
//! as ink, and "Start: Automatically" as the Play effect PowerPoint writes. Each is read from or
//! patched into the package around `craft_pptx::import` / `craft_pptx::export`.

use std::borrow::Cow;
use std::sync::Arc;

use deckcraft_model::anim::{AnimClass, AnimStart, Animation};
use deckcraft_model::text::{Paragraph, TextBody};
use deckcraft_model::{Geom, PhType, Placeholder, Presentation, Shape, ShapeId, ShapeKind, Xfrm};

use crate::PptxError;

/// The views PowerPoint knows for `p:viewPr lastView`; only these are written.
const VIEWS: [&str; 8] =
    ["sldMasterView", "notesMasterView", "handoutView", "notesView", "outlineView", "sldSorterView", "sldThumbnailView", "sldView"];

/// The placeholders of the notes master PowerPoint makes for a deck that has none (the same ones
/// the writer puts in such a deck), for commands that edit its header and footer.
pub fn notes_master_shapes(size: deckcraft_geom::Size) -> Vec<Shape> {
    let (w, h) = (size.width, size.height);
    let mk = |id: u32, name: &str, kind: PhType, idx: u32, x: f64, y: f64, ww: f64, hh: f64| Shape {
        id: ShapeId(id),
        name: name.into(),
        xfrm: Some(Xfrm::new(x, y, ww, hh)),
        ph: Some(Placeholder { kind, idx, size: (kind != PhType::SlideImage).then(|| "quarter".to_string()), ..Default::default() }),
        text: (kind != PhType::SlideImage).then(TextBody::default),
        ..Default::default()
    };
    let mut img = mk(4, "Slide Image Placeholder 3", PhType::SlideImage, 2, w * 0.125, h * 0.125, w * 0.75, h * 0.375);
    img.fill = Some(deckcraft_model::Fill::None);
    img.line = Some(deckcraft_model::Line::solid(deckcraft_model::ColorRef::rgb(deckcraft_color::Rgba::BLACK), 1.0));
    let mut body = mk(5, "Notes Placeholder 4", PhType::Body, 3, w * 0.1, h * 0.53, w * 0.8, h * 0.36);
    if let Some(t) = body.text.as_mut() {
        t.paragraphs = vec![Paragraph::new("Click to edit Master text styles")];
    }
    vec![
        mk(2, "Header Placeholder 1", PhType::Header, 0, 0.0, 0.0, w * 0.43, h * 0.05),
        mk(3, "Date Placeholder 2", PhType::Date, 1, w * 0.57, 0.0, w * 0.43, h * 0.05),
        img,
        body,
        mk(6, "Footer Placeholder 5", PhType::Footer, 4, 0.0, h * 0.95, w * 0.43, h * 0.05),
        mk(7, "Slide Number Placeholder 6", PhType::SlideNum, 5, w * 0.57, h * 0.95, w * 0.43, h * 0.05),
    ]
}

/// Everything read after `craft_pptx` has made the model: Mark as Final out of the kept custom
/// properties, the password to modify and `lastView` from the package, ink groups back to ink,
/// automatic Play effects back to the clip's `autoplay` option, and Return to Zoom from the
/// zoom choices (see [`crate::zoom`]).
pub(crate) fn after_import(bytes: &[u8], p: &mut Presentation) {
    p.props.mark_as_final = crate::protect::take_mark_as_final(&mut p.kept_parts);
    read_package_extras(bytes, p);
    crate::zoom::read_package(bytes, p);
    for slide in &mut p.slides {
        if slide.shapes.iter().any(is_ink_group) {
            ink_back(&mut Arc::make_mut(slide).shapes);
        }
        if slide.animations.iter().any(|a| a.class == AnimClass::Media) {
            let s = Arc::make_mut(slide);
            autoplay_back(&s.shapes, &mut s.animations);
        }
    }
}

fn read_package_extras(bytes: &[u8], p: &mut Presentation) {
    let Ok(mut pkg) = craft_opc::LazyPackage::open(bytes, &craft_pptx::LIMITS) else { return };
    let root_rels = pkg.rels("").unwrap_or_default();
    let pres_path = root_rels.first("officeDocument").map(|r| r.target.clone()).unwrap_or_else(|| "ppt/presentation.xml".into());
    if let Ok(Some(b)) = pkg.read_limited(&pres_path, craft_pptx::MAX_XML_PART as u64)
        && let Ok(root) = craft_drawingml::xmlx::parse(&b)
    {
        p.modify_verifier = root.child(craft_xml::Local("modifyVerifier")).and_then(crate::protect::read_modify_verifier);
    }
    let pres_rels = pkg.rels(&pres_path).unwrap_or_default();
    if let Some(view) = pres_rels.first("viewProps").map(|r| r.target.clone())
        && let Ok(Some(b)) = pkg.read_limited(&view, craft_pptx::MAX_XML_PART as u64)
        && let Ok(root) = craft_drawingml::xmlx::parse(&b)
    {
        p.last_view = root.attr_local("lastView").filter(|v| *v != "sldView" && v.len() < 40).map(String::from);
    }
}

fn is_ink_group(s: &Shape) -> bool {
    s.name.starts_with("Ink") && matches!(&s.kind, ShapeKind::Group { children, .. } if !children.is_empty())
}

/// Ink written by DeckCraft (a group named `Ink…` of stroked, unfilled freeforms named `Ink N`,
/// see craft-pptx's `ink_shape`) comes back as ink, so it stays ink after a save and reopen
/// (Draw › Ink to Shape keeps working). Other groups are left alone.
pub fn ink_back(shapes: &mut [Shape]) {
    for sh in shapes.iter_mut() {
        if !is_ink_group(sh) {
            continue;
        }
        let ShapeKind::Group { children, .. } = &sh.kind else { continue };
        let mut strokes = Vec::new();
        for c in children {
            let (Geom::Custom { paths }, Some(x), Some(line)) = (&c.geom, c.xfrm.as_ref(), c.line.as_ref()) else {
                strokes.clear();
                break;
            };
            if !c.name.starts_with("Ink") || !matches!(c.fill, Some(deckcraft_model::Fill::None)) {
                strokes.clear();
                break;
            }
            let Some(path) = paths.first() else { continue };
            let (sx, sy) = (x.w / path.w.max(1e-9), x.h / path.h.max(1e-9));
            let nums: Vec<f64> = path.d.split_whitespace().filter_map(|t| t.parse::<f64>().ok()).collect();
            let points: Vec<(f64, f64, f32)> = nums.as_chunks::<2>().0.iter().map(|[px, py]| (x.x + px * sx, x.y + py * sy, 0.5)).collect();
            let color = match line.fill.as_ref() {
                Some(deckcraft_model::Fill::Solid { color }) => color.clone(),
                _ => deckcraft_model::style::ColorRef::rgb(deckcraft_color::Rgba::BLACK),
            };
            let highlighter = color.alpha() < 0.99;
            let rgb = match &color.base {
                deckcraft_model::style::ColorBase::Rgb { rgb } => *rgb,
                _ => deckcraft_color::Rgba::BLACK,
            };
            if points.len() >= 2 {
                strokes.push(deckcraft_model::InkStroke { points, color: rgb.with_alpha(255), width: line.width.unwrap_or(1.5), highlighter });
            }
        }
        if !strokes.is_empty() {
            sh.kind = ShapeKind::Ink { strokes };
        }
    }
}

/// The Play effects before the first click that made a clip "Start: Automatically" (the import
/// set its `autoplay`) leave the animation list, so the option has one source and a save writes
/// the effect back once (see [`with_autoplay_effects`]).
fn autoplay_back(shapes: &[Shape], anims: &mut Vec<Animation>) {
    let autoplays = |id: ShapeId| deckcraft_model::find_shape(shapes, id).is_some_and(|s| matches!(&s.kind, ShapeKind::Media(m) if m.autoplay));
    let mut remove = vec![];
    for (i, a) in anims.iter().enumerate() {
        if a.trigger.is_some() {
            continue;
        }
        if a.start == AnimStart::OnClick {
            break;
        }
        if a.class == AnimClass::Media && a.effect == "play" && autoplays(a.shape) {
            remove.push(i);
        }
    }
    for i in remove.into_iter().rev() {
        anims.remove(i);
    }
}

/// The slide's audio and video clips, depth-first (groups included).
fn media_clips(shapes: &[Shape]) -> Vec<(ShapeId, &deckcraft_model::MediaClip)> {
    let mut out = vec![];
    deckcraft_model::walk(shapes, &mut |s, _| {
        if let ShapeKind::Media(m) = &s.kind {
            out.push((s.id, m));
        }
    });
    out
}

/// Does `anims` already play `shape`'s media without a click (a Media effect that is With or
/// After Previous before the first click)? Then "Start: Automatically" is already in the file.
fn plays_automatically(anims: &[Animation], shape: ShapeId) -> bool {
    anims
        .iter()
        .filter(|a| a.trigger.is_none())
        .take_while(|a| a.start != AnimStart::OnClick)
        .any(|a| a.shape == shape && a.class == AnimClass::Media && a.effect == "play")
}

/// The presentation to write: "Start: Automatically" is a Play effect at the start of the main
/// sequence (After Previous, before any click), as PowerPoint writes it. Clips that ask for it
/// and have none get one, ahead of the slide's own animations as PowerPoint orders them.
pub(crate) fn with_autoplay_effects(p: &Presentation) -> Cow<'_, Presentation> {
    let auto_for = |s: &deckcraft_model::Slide| -> Vec<Animation> {
        media_clips(&s.shapes)
            .into_iter()
            .filter(|(id, m)| m.autoplay && !plays_automatically(&s.animations, *id))
            .map(|(id, m)| Animation {
                shape: id,
                class: AnimClass::Media,
                effect: "play".into(),
                start: AnimStart::AfterPrevious,
                duration_ms: m.duration_ms.max(1),
                ..Default::default()
            })
            .collect()
    };
    if !p.slides.iter().any(|s| !auto_for(s).is_empty()) {
        return Cow::Borrowed(p);
    }
    let mut out = p.clone();
    for slide in &mut out.slides {
        let auto = auto_for(slide);
        if auto.is_empty() {
            continue;
        }
        let s = Arc::make_mut(slide);
        s.animations = auto.into_iter().chain(s.animations.drain(..)).collect();
    }
    Cow::Owned(out)
}

/// The kept parts to write, with Mark as Final in the custom properties.
pub(crate) fn kept_parts_for_export(p: &Presentation, out: &mut craft_pptx::Presentation) {
    if !p.props.mark_as_final {
        return;
    }
    out.kept_parts = crate::protect::with_mark_as_final(&p.kept_parts, true)
        .into_iter()
        .map(|k| craft_pptx::KeptPart { name: k.name, content_type: k.content_type, xml: k.xml, rel_type: k.rel_type, from_root: k.from_root })
        .collect();
}

/// The password to modify into `ppt/presentation.xml` and `lastView` into `ppt/viewProps.xml`,
/// which the craft-pptx writer has no fields for.
pub(crate) fn patch_package(p: &Presentation, bytes: Vec<u8>) -> Result<Vec<u8>, PptxError> {
    let last_view = p.last_view.as_deref().filter(|v| VIEWS.contains(v));
    if p.modify_verifier.is_none() && last_view.is_none() {
        return Ok(bytes);
    }
    let pkg = craft_opc::Package::open(&bytes, &craft_pptx::LIMITS).map_err(|e| PptxError::Write(e.to_string()))?;
    let pres_path = pkg.rels("").first("officeDocument").map(|r| r.target.clone()).unwrap_or_else(|| "ppt/presentation.xml".into());
    let pres_rels = pkg.rels(&pres_path);
    let mut patches: std::collections::HashMap<String, Vec<u8>> = std::collections::HashMap::new();
    if let Some(v) = &p.modify_verifier
        && let Some(xml) = pkg.get(&pres_path).and_then(|b| std::str::from_utf8(b).ok())
    {
        let el = crate::protect::modify_verifier_xml(v);
        // CT_Presentation puts the password to modify after defaultTextStyle, before extLst.
        let at = xml
            .find("</p:defaultTextStyle>")
            .map(|i| i + "</p:defaultTextStyle>".len())
            .or_else(|| xml.rfind("<p:extLst"))
            .or_else(|| xml.rfind("</p:presentation>"));
        if let Some(at) = at {
            let mut s = xml.to_string();
            s.insert_str(at, &el);
            patches.insert(pres_path.clone(), s.into_bytes());
        }
    }
    if let Some(view) = last_view
        && let Some(path) = pres_rels.first("viewProps").map(|r| r.target.clone())
        && let Some(xml) = pkg.get(&path).and_then(|b| std::str::from_utf8(b).ok())
        && !xml.contains("lastView=")
        && let Some(at) = xml.find("<p:viewPr").map(|i| i + "<p:viewPr".len())
    {
        let mut s = xml.to_string();
        s.insert_str(at, &format!(" lastView=\"{view}\""));
        patches.insert(path, s.into_bytes());
    }
    if patches.is_empty() {
        return Ok(bytes);
    }
    let entries: Vec<(String, Vec<u8>)> = pkg
        .names()
        .filter_map(|name| {
            let data = patches.remove(name).or_else(|| pkg.get(name).map(<[u8]>::to_vec))?;
            Some((name.to_string(), data))
        })
        .collect();
    craft_opc::zip_entries(&entries).map_err(|e| PptxError::Write(e.to_string()))
}
