//! Return to Zoom: a zoom saves as PowerPoint's `mc:AlternateContent` zoom frame and reads back.
use std::io::Read;
use std::sync::Arc;

use deckcraft_model::style::PictureFill;
use deckcraft_model::text::{Action, Hyperlink};
use deckcraft_model::{Presentation, Section, Shape, ShapeId, ShapeKind, SlideId, Xfrm, defaults};

/// Four slides in two sections ("Intro": 1–2, "Body": 3–4) and a zoom on slide 1 named `name`
/// that jumps to `target` and returns after `back`.
fn deck(name: &str, target: usize, back: Option<usize>) -> Presentation {
    let mut p = defaults::new_presentation(None);
    let layout = p.slides[0].layout;
    for _ in 0..3 {
        let s = defaults::new_slide(&mut p, layout).expect("slide");
        p.slides.push(Arc::new(s));
    }
    let ids: Vec<SlideId> = p.slides.iter().map(|s| s.id).collect();
    p.sections = vec![Section { name: "Intro".into(), slides: ids[..2].to_vec() }, Section { name: "Body".into(), slides: ids[2..].to_vec() }];
    let image = image::RgbaImage::from_pixel(4, 3, image::Rgba([0, 0, 128, 255]));
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(image).write_to(&mut png, image::ImageFormat::Png).expect("PNG");
    let media = p.add_media("zoom-1.png", "image/png", png.into_inner()).expect("media");
    let zoom = Shape {
        id: ShapeId(40),
        name: name.into(),
        descr: "Body".into(),
        xfrm: Some(Xfrm::new(100.0, 100.0, 160.0, 90.0)),
        kind: ShapeKind::Picture { fill: PictureFill { media, ..Default::default() } },
        click: Some(Hyperlink {
            action: Action::Slide { slide: ids[target] },
            tooltip: "Body".into(),
            highlight_click: false,
            zoom_return: back.map(|i| ids[i]),
            sound: None,
            stop_sound: false,
        }),
        ..Default::default()
    };
    Arc::make_mut(&mut p.slides[0]).shapes.push(zoom);
    p
}

fn slide_xml(bytes: &[u8], n: usize) -> String {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("package");
    let mut xml = String::new();
    z.by_name(&format!("ppt/slides/slide{n}.xml")).expect("slide part").read_to_string(&mut xml).expect("slide xml");
    xml
}

fn zoom(p: &Presentation) -> &Hyperlink {
    let sh = p.slides[0].shapes.iter().find(|s| s.id == ShapeId(40)).expect("the zoom picture survives");
    assert!(matches!(sh.kind, ShapeKind::Picture { .. }), "the zoom stays a picture: {:?}", sh.kind);
    sh.click.as_ref().expect("the zoom keeps its slide link")
}

fn ids(p: &Presentation) -> Vec<SlideId> {
    p.slides.iter().map(|s| s.id).collect()
}

/// The package with `slide1.xml` replaced by `f(slide1.xml)`.
fn with_slide1(bytes: &[u8], f: impl Fn(&str) -> String) -> Vec<u8> {
    use std::io::Write;
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("package");
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for i in 0..z.len() {
        let mut e = z.by_index(i).expect("entry");
        let name = e.name().to_string();
        let mut data = vec![];
        e.read_to_end(&mut data).expect("entry data");
        if name == "ppt/slides/slide1.xml" {
            data = f(std::str::from_utf8(&data).expect("utf8")).into_bytes();
        }
        out.start_file(name, zip::write::SimpleFileOptions::default()).expect("start");
        out.write_all(&data).expect("write");
    }
    out.finish().expect("finish").into_inner()
}

#[test]
fn a_summary_zoom_keeps_return_to_zoom_through_save_and_open() {
    let mut p = deck("Summary Zoom 3", 2, Some(3));
    for _ in 0..2 {
        let bytes = deckcraft_pptx::export(&p).expect("export");
        let xml = slide_xml(&bytes, 1);
        assert!(xml.contains(r#"Requires="psuz""#), "PowerPoint's summary zoom choice: {xml}");
        assert!(xml.contains("<psuz:summaryZm><psuz:summaryZmObj sectionId=\"{"), "the zoom names its section: {xml}");
        assert!(xml.contains(r#"returnToParent="1""#), "Return to Zoom is on: {xml}");
        assert!(xml.contains("<mc:Fallback><p:pic>"), "the linked picture stays the fallback: {xml}");
        assert!(craft_drawingml::xmlx::parse(xml.as_bytes()).is_ok(), "the slide stays well-formed");
        p = deckcraft_pptx::import(&bytes).expect("import");
        let ids = ids(&p);
        let h = zoom(&p);
        assert_eq!(h.action, Action::Slide { slide: ids[2] });
        assert_eq!(h.zoom_return, Some(ids[3]), "the show returns after the section's last slide");
    }
}

#[test]
fn a_section_zoom_returns_after_its_sections_last_slide() {
    let bytes = deckcraft_pptx::export(&deck("Section Zoom 3", 2, Some(3))).expect("export");
    let xml = slide_xml(&bytes, 1);
    assert!(xml.contains(r#"<mc:Choice xmlns:psez="http://schemas.microsoft.com/office/powerpoint/2016/sectionzoom" Requires="psez">"#), "{xml}");
    assert!(xml.contains("<psez:sectionZm><psez:sectionZmObj sectionId="), "{xml}");
    let p = deckcraft_pptx::import(&bytes).expect("import");
    assert_eq!(zoom(&p).zoom_return, Some(ids(&p)[3]));
}

#[test]
fn a_slide_zoom_with_and_without_return_to_zoom() {
    let bytes = deckcraft_pptx::export(&deck("Slide Zoom 2", 1, None)).expect("export");
    let xml = slide_xml(&bytes, 1);
    assert!(xml.contains(r#"Requires="pslz""#) && xml.contains(r#"<pslz:sldZmObj sldId="257">"#), "{xml}");
    assert!(xml.contains(r#"returnToParent="0""#), "Return to Zoom is off: {xml}");
    let p = deckcraft_pptx::import(&bytes).expect("import");
    assert_eq!(zoom(&p).action, Action::Slide { slide: ids(&p)[1] });
    assert_eq!(zoom(&p).zoom_return, None, "a slide zoom without Return to Zoom stays without it");

    let bytes = deckcraft_pptx::export(&deck("Slide Zoom 2", 1, Some(1))).expect("export");
    assert!(slide_xml(&bytes, 1).contains(r#"returnToParent="1""#));
    let p = deckcraft_pptx::import(&bytes).expect("import");
    assert_eq!(zoom(&p).zoom_return, Some(ids(&p)[1]));
}

#[test]
fn a_picture_with_a_slide_link_is_not_a_zoom() {
    let bytes = deckcraft_pptx::export(&deck("Picture 2", 1, None)).expect("export");
    let xml = slide_xml(&bytes, 1);
    assert!(!xml.contains("AlternateContent"), "a plain linked picture stays a plain picture: {xml}");
    assert_eq!(zoom(&deckcraft_pptx::import(&bytes).expect("import")).zoom_return, None);
}

#[test]
fn a_powerpoint_slide_zoom_reads_return_to_zoom() {
    // As PowerPoint writes a Slide Zoom: the zoom frame with returnToParent left at its default
    // (true), and the linked picture as the fallback.
    let plain = deckcraft_pptx::export(&deck("Picture 2", 1, None)).expect("export");
    let bytes = with_slide1(&plain, |xml| {
        let a = xml.find("<p:pic>").expect("picture");
        let b = xml.find("</p:pic>").expect("picture end") + "</p:pic>".len();
        let pic = &xml[a..b];
        let frame = concat!(
            r#"<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006">"#,
            r#"<mc:Choice xmlns:pslz="http://schemas.microsoft.com/office/powerpoint/2016/slidezoom" Requires="pslz">"#,
            r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="40" name="Slide Zoom 39"/><p:cNvGraphicFramePr>"#,
            r#"<a:graphicFrameLocks noChangeAspect="1"/></p:cNvGraphicFramePr><p:nvPr><p:extLst><p:ext uri="{D42A27DB-BD31-4B8C-83A1-F6EECF244321}">"#,
            r#"<p14:modId xmlns:p14="http://schemas.microsoft.com/office/powerpoint/2010/main" val="1234"/></p:ext></p:extLst></p:nvPr></p:nvGraphicFramePr>"#,
            r#"<p:xfrm><a:off x="1270000" y="1270000"/><a:ext cx="2032000" cy="1143000"/></p:xfrm><a:graphic>"#,
            r#"<a:graphicData uri="http://schemas.microsoft.com/office/powerpoint/2016/slidezoom"><pslz:sldZm>"#,
            r#"<pslz:sldZmObj sldId="257" cId="2951214110"><pslz:zmPr id="{8C3B6F0E-2C4A-4E37-9D8B-6A1A1F0B4C21}" transitionDur="1000">"#,
            r#"<p166:blipFill xmlns:p166="http://schemas.microsoft.com/office/powerpoint/2016/6/main"><a:blip r:embed="rId3"/><a:stretch><a:fillRect/></a:stretch></p166:blipFill>"#,
            r#"<p166:spPr xmlns:p166="http://schemas.microsoft.com/office/powerpoint/2016/6/main"><a:xfrm><a:off x="0" y="0"/><a:ext cx="2032000" cy="1143000"/></a:xfrm>"#,
            r#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:ln w="3175"><a:solidFill><a:prstClr val="ltGray"/></a:solidFill></a:ln></p166:spPr>"#,
            r#"</pslz:zmPr></pslz:sldZmObj></pslz:sldZm></a:graphicData></a:graphic></p:graphicFrame></mc:Choice><mc:Fallback>"#,
        );
        format!("{}{frame}{pic}</mc:Fallback></mc:AlternateContent>{}", &xml[..a], &xml[b..])
    });
    let p = deckcraft_pptx::import(&bytes).expect("import");
    assert_eq!(zoom(&p).action, Action::Slide { slide: ids(&p)[1] });
    assert_eq!(zoom(&p).zoom_return, Some(ids(&p)[1]), "returnToParent defaults to true");

    let off = with_slide1(&bytes, |xml| xml.replace(r#"transitionDur="1000""#, r#"returnToParent="0" transitionDur="1000""#));
    assert_eq!(zoom(&deckcraft_pptx::import(&off).expect("import")).zoom_return, None);
}
