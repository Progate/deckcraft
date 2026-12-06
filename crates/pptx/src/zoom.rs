//! Zooms (Insert › Zoom) the way PowerPoint saves them: an `mc:AlternateContent` whose choice is a
//! `p:graphicFrame` holding the zoom object ([MS-PPTX] `pslz:sldZm`, `psez:sectionZm`,
//! `psuz:summaryZm`) with its `zmPr returnToParent`, and whose fallback is the linked picture
//! craft-pptx writes. craft-pptx keeps only the fallback, so Return to Zoom is patched into the
//! written slides here and read back from the choice after import.

use deckcraft_model::text::{Action, Hyperlink};
use deckcraft_model::{Presentation, Shape, ShapeId, ShapeKind, SlideId};

use crate::PptxError;

const NS_MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
const NS_P166: &str = "http://schemas.microsoft.com/office/powerpoint/2016/6/main";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Slide,
    Section,
    Summary,
}

impl Kind {
    /// The `Requires` prefix, its namespace (also the `a:graphicData` uri), the zoom element and
    /// its object element.
    fn names(self) -> (&'static str, &'static str, &'static str, &'static str) {
        match self {
            Kind::Slide => ("pslz", "http://schemas.microsoft.com/office/powerpoint/2016/slidezoom", "sldZm", "sldZmObj"),
            Kind::Section => ("psez", "http://schemas.microsoft.com/office/powerpoint/2016/sectionzoom", "sectionZm", "sectionZmObj"),
            Kind::Summary => ("psuz", "http://schemas.microsoft.com/office/powerpoint/2016/summaryzoom", "summaryZm", "summaryZmObj"),
        }
    }

    /// The kind Insert › Zoom names the picture after ("Summary Zoom 2").
    fn from_name(name: &str) -> Option<Kind> {
        [("Slide Zoom", Kind::Slide), ("Section Zoom", Kind::Section), ("Summary Zoom", Kind::Summary)]
            .into_iter()
            .find_map(|(prefix, k)| name.starts_with(prefix).then_some(k))
    }
}

/// The presentation part's slide list (`p:sldId` id and slide part) and sections (`p14:section`
/// id and the `p14:sldId` ids it holds).
struct PresIndex {
    slides: Vec<(u32, Option<String>)>,
    sections: Vec<(String, Vec<u32>)>,
}

fn pres_index(pres: &craft_xml::El, rels: &craft_opc::Rels) -> PresIndex {
    let slides = pres
        .child(craft_xml::Local("sldIdLst"))
        .map(|l| {
            l.children(craft_xml::Local("sldId"))
                .map(|s| (s.attr_u32("id").unwrap_or(0), s.attr_local("r:id").and_then(|rid| rels.target(rid)).map(String::from)))
                .collect()
        })
        .unwrap_or_default();
    let sections = pres
        .find(craft_xml::Local("sectionLst"))
        .map(|l| {
            l.children(craft_xml::Local("section"))
                .map(|s| {
                    let ids = s
                        .child(craft_xml::Local("sldIdLst"))
                        .map(|l| l.children(craft_xml::Local("sldId")).filter_map(|x| x.attr_u32("id")).collect())
                        .unwrap_or_default();
                    (s.attr("id").unwrap_or("").to_string(), ids)
                })
                .collect()
        })
        .unwrap_or_default();
    PresIndex { slides, sections }
}

/// A zoom to write: the picture's `cNvPr` id, the zoom kind, its target (`p:sldId` id or section
/// id) and Return to Zoom.
struct ZoomOut {
    spid: u32,
    kind: Kind,
    sld_id: u32,
    section: String,
    back: bool,
}

/// The slide's zoom pictures. A picture is a zoom when Insert › Zoom named it so, or when its
/// slide link returns to the zoom; a section or summary zoom whose target slide starts no section
/// in the file is written as a slide zoom.
fn zooms_of(p: &Presentation, shapes: &[Shape], idx: &PresIndex) -> Vec<ZoomOut> {
    let mut out = vec![];
    crate::assign_spids(shapes, |spid, s| {
        let (ShapeKind::Picture { .. }, Some(h)) = (&s.kind, &s.click) else { return };
        let Action::Slide { slide } = h.action else { return };
        let Some(kind) = Kind::from_name(&s.name).or(h.zoom_return.map(|_| Kind::Slide)) else { return };
        let Some(&(sld_id, _)) = p.slide_index(slide).and_then(|i| idx.slides.get(i)) else { return };
        let section = idx.sections.iter().find(|(_, ids)| ids.first() == Some(&sld_id)).map(|(g, _)| g.clone());
        let (kind, section) = match (kind, section) {
            (Kind::Slide, _) | (_, None) => (Kind::Slide, String::new()),
            (k, Some(g)) => (k, g),
        };
        out.push(ZoomOut { spid, kind, sld_id, section, back: h.zoom_return.is_some() });
    });
    out
}

/// `xml[from..to]` between `open` and the next `close`, both included.
fn span<'a>(xml: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let a = xml.find(open)?;
    let b = xml[a..].find(close)? + a + close.len();
    Some(&xml[a..b])
}

/// The value of the first `name="…"` in `xml`.
fn attr_in<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let key = format!("{name}=\"");
    let a = xml.find(&key)? + key.len();
    Some(&xml[a..a + xml[a..].find('"')?])
}

/// The `mc:AlternateContent` PowerPoint writes for a zoom, around the craft-pptx picture `pic`.
fn alternate_content(pic: &str, z: &ZoomOut, guid: &str) -> Option<String> {
    let embed = attr_in(pic, "r:embed")?;
    let xfrm = span(pic, "<a:xfrm", "</a:xfrm>")?;
    let ext = span(xfrm, "<a:ext ", "/>")?;
    let cnvpr = span(pic, "<p:cNvPr ", ">")?;
    let cnvpr = format!("{}/>", cnvpr.trim_end_matches('>').trim_end_matches('/'));
    let frame_xfrm = format!("<p:xfrm{}</p:xfrm>", xfrm.trim_start_matches("<a:xfrm").trim_end_matches("</a:xfrm>"));
    let (prefix, ns, zm, obj) = z.kind.names();
    let target = match z.kind {
        Kind::Slide => format!(" sldId=\"{}\"", z.sld_id),
        Kind::Section | Kind::Summary => format!(" sectionId=\"{}\"", z.section),
    };
    // CT_SummaryZoom requires a layout after its objects; a fixed layout keeps the tile where it is.
    let layout = if z.kind == Kind::Summary { format!("<{prefix}:fixedLayout/>") } else { String::new() };
    let back = if z.back { "1" } else { "0" };
    Some(format!(
        "<mc:AlternateContent xmlns:mc=\"{NS_MC}\"><mc:Choice xmlns:{prefix}=\"{ns}\" Requires=\"{prefix}\"><p:graphicFrame><p:nvGraphicFramePr>{cnvpr}\
         <p:cNvGraphicFramePr><a:graphicFrameLocks noChangeAspect=\"1\"/></p:cNvGraphicFramePr><p:nvPr/></p:nvGraphicFramePr>{frame_xfrm}\
         <a:graphic><a:graphicData uri=\"{ns}\"><{prefix}:{zm}><{prefix}:{obj}{target}><{prefix}:zmPr id=\"{guid}\" returnToParent=\"{back}\">\
         <p166:blipFill xmlns:p166=\"{NS_P166}\"><a:blip r:embed=\"{embed}\"/><a:stretch><a:fillRect/></a:stretch></p166:blipFill>\
         <p166:spPr xmlns:p166=\"{NS_P166}\"><a:xfrm><a:off x=\"0\" y=\"0\"/>{ext}</a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p166:spPr>\
         </{prefix}:zmPr></{prefix}:{obj}>{layout}</{prefix}:{zm}></a:graphicData></a:graphic></p:graphicFrame></mc:Choice>\
         <mc:Fallback>{pic}</mc:Fallback></mc:AlternateContent>"
    ))
}

/// Wrap each zoom picture of a written slide in its zoom `mc:AlternateContent`.
fn patch_slide(xml: &str, slide: usize, zooms: &[ZoomOut]) -> Option<String> {
    let mut out = xml.to_string();
    let mut changed = false;
    for z in zooms {
        let needle = format!("<p:cNvPr id=\"{}\"", z.spid);
        let mut from = 0;
        while let Some(rel) = out[from..].find(&needle) {
            let start = from + rel;
            let after = start + needle.len();
            from = after;
            if !out.as_bytes().get(after).is_some_and(|b| matches!(b, b' ' | b'/' | b'>')) {
                continue;
            }
            let Some((crate::ShapeOwner::Pic, end)) = crate::owning_shape_end(&out, start, after) else { continue };
            let Some(pic_start) = out[..start].rfind("<p:pic>") else { break };
            if out[..pic_start].ends_with("<mc:Fallback>") {
                break;
            }
            let pic_end = end + "</p:pic>".len();
            let guid = craft_drawingml::table::styles::guid(&format!("zoom:{slide}:{}", z.spid));
            if let Some(ac) = alternate_content(&out[pic_start..pic_end], z, &guid) {
                out.replace_range(pic_start..pic_end, &ac);
                changed = true;
            }
            break;
        }
    }
    changed.then_some(out)
}

/// Write each zoom picture as PowerPoint's zoom with its Return to Zoom (`returnToParent`).
pub(crate) fn patch_package(p: &Presentation, bytes: Vec<u8>) -> Result<Vec<u8>, PptxError> {
    let has_zoom = p.slides.iter().any(|s| {
        let mut any = false;
        deckcraft_model::walk(&s.shapes, &mut |sh, _| {
            any |= matches!(sh.kind, ShapeKind::Picture { .. })
                && sh.click.as_ref().is_some_and(|h| matches!(h.action, Action::Slide { .. }))
                && (Kind::from_name(&sh.name).is_some() || sh.click.as_ref().is_some_and(|h| h.zoom_return.is_some()));
        });
        any
    });
    if !has_zoom {
        return Ok(bytes);
    }
    let pkg = craft_opc::Package::open(&bytes, &craft_pptx::LIMITS).map_err(|e| PptxError::Write(e.to_string()))?;
    let pres_path = pkg.rels("").first("officeDocument").map(|r| r.target.clone()).unwrap_or_else(|| "ppt/presentation.xml".into());
    let Some(pres) = pkg.get(&pres_path).and_then(|b| craft_drawingml::xmlx::parse(b).ok()) else { return Ok(bytes) };
    let idx = pres_index(&pres, &pkg.rels(&pres_path));
    let mut patches: std::collections::HashMap<String, Vec<u8>> = std::collections::HashMap::new();
    for (i, slide) in p.slides.iter().enumerate() {
        let zooms = zooms_of(p, &slide.shapes, &idx);
        if zooms.is_empty() {
            continue;
        }
        let Some((_, Some(path))) = idx.slides.get(i) else { continue };
        if let Some(xml) = pkg.get(path).and_then(|b| std::str::from_utf8(b).ok())
            && let Some(patched) = patch_slide(xml, i, &zooms)
        {
            patches.insert(path.clone(), patched.into_bytes());
        }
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

/// Read Return to Zoom back from the zoom choices craft-pptx skipped for their fallback picture:
/// a slide zoom returns after its slide, a section or summary zoom after its section's last slide
/// (`returnToParent` defaults to true).
pub(crate) fn read_package(bytes: &[u8], p: &mut Presentation) {
    let Ok(mut pkg) = craft_opc::LazyPackage::open(bytes, &craft_pptx::LIMITS) else { return };
    let root_rels = pkg.rels("").unwrap_or_default();
    let pres_path = root_rels.first("officeDocument").map(|r| r.target.clone()).unwrap_or_else(|| "ppt/presentation.xml".into());
    let Ok(Some(b)) = pkg.read_limited(&pres_path, craft_pptx::MAX_XML_PART as u64) else { return };
    let Ok(pres) = craft_drawingml::xmlx::parse(&b) else { return };
    let idx = pres_index(&pres, &pkg.rels(&pres_path).unwrap_or_default());
    // Slides the import left out would shift the mapping from `p:sldId` to model slides.
    if idx.slides.len() != p.slides.len() {
        return;
    }
    let slide_of = |sld_id: u32| idx.slides.iter().position(|(id, _)| *id == sld_id).and_then(|i| p.slides.get(i)).map(|s| s.id);
    let mut found: Vec<(usize, u32, SlideId, Option<SlideId>)> = vec![];
    for (i, (_, path)) in idx.slides.iter().enumerate() {
        let Some(path) = path else { continue };
        let Ok(Some(xml)) = pkg.read_limited(path, craft_pptx::MAX_XML_PART as u64) else { continue };
        if !xml.windows(4).any(|w| w == b"zmPr") {
            continue;
        }
        let Ok(root) = craft_drawingml::xmlx::parse(&xml) else { continue };
        for ac in root.find_all(craft_xml::Local("AlternateContent")) {
            let Some(choice) = ac.children(craft_xml::Local("Choice")).find(|c| c.find(craft_xml::Local("zmPr")).is_some()) else { continue };
            let Some(zm) = choice.find(craft_xml::Local("zmPr")) else { continue };
            let back = zm.flag("returnToParent", true);
            let target = if let Some(o) = choice.find(craft_xml::Local("sldZmObj")) {
                o.attr_u32("sldId").and_then(slide_of).map(|s| (s, s))
            } else {
                let o = choice.find(craft_xml::Local("sectionZmObj")).or_else(|| choice.find(craft_xml::Local("summaryZmObj")));
                o.and_then(|o| o.attr("sectionId"))
                    .and_then(|g| idx.sections.iter().find(|(id, _)| id.eq_ignore_ascii_case(g)))
                    .and_then(|(_, ids)| Some((slide_of(*ids.first()?)?, slide_of(*ids.last()?)?)))
            };
            let Some((first, last)) = target else { continue };
            let Some(spid) = ac.child(craft_xml::Local("Fallback")).and_then(|f| f.find(craft_xml::Local("cNvPr"))).and_then(|c| c.attr_u32("id"))
            else {
                continue;
            };
            found.push((i, spid, first, back.then_some(last)));
        }
    }
    for (i, spid, first, back) in found {
        let Some(slide) = p.slides.get_mut(i) else { continue };
        let slide = std::sync::Arc::make_mut(slide);
        let Some(sh) = deckcraft_model::find_shape_mut(&mut slide.shapes, ShapeId(spid)) else { continue };
        if !matches!(sh.kind, ShapeKind::Picture { .. }) {
            continue;
        }
        let h = sh.click.get_or_insert_with(|| Hyperlink {
            action: Action::Slide { slide: first },
            tooltip: String::new(),
            highlight_click: false,
            zoom_return: None,
            sound: None,
            stop_sound: false,
        });
        if matches!(h.action, Action::Slide { .. }) {
            h.zoom_return = back;
        }
    }
}
