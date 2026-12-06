//! What the Progate PowerPoint course checks in saved files: chart elements, media playback
//! options, Mark as Final, the password to modify and Inspect Document. Each feature is made with
//! the same commands the UI runs, saved as .pptx, checked as PowerPoint XML and read back.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::io::Read;

use deckcraft_engine::{DocLock, Session};
use deckcraft_model::{KeptPart, ShapeKind};
use serde_json::json;

fn part(bytes: &[u8], name: &str) -> String {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("zip");
    let mut out = String::new();
    z.by_name(name).unwrap_or_else(|_| panic!("no part {name}")).read_to_string(&mut out).expect("utf8");
    out
}

fn has_part(bytes: &[u8], name: &str) -> bool {
    zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("zip").by_name(name).is_ok()
}

fn save(s: &Session) -> Vec<u8> {
    deckcraft_pptx::export(&s.doc().unwrap().doc).expect("export")
}

/// The first chart part's XML.
fn chart_xml(bytes: &[u8]) -> String {
    let z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("zip");
    let name = z.file_names().find(|n| n.starts_with("ppt/charts/chart") && n.ends_with(".xml")).expect("a chart part").to_string();
    part(bytes, &name)
}

fn first_chart(p: &deckcraft_model::Presentation) -> deckcraft_model::chart::Chart {
    let mut found = None;
    deckcraft_model::walk(&p.slides[0].shapes, &mut |s, _| {
        if let ShapeKind::Chart(c) = &s.kind {
            found.get_or_insert_with(|| (**c).clone());
        }
    });
    found.expect("a chart")
}

#[test]
fn chart_elements_are_saved_as_chart_xml_and_read_back() {
    let mut s = Session::with_new();
    s.execute("insert.chart", &json!({"type": "column"})).unwrap();
    s.execute(
        "chart.options",
        &json!({"title": "売上", "legend": "b", "dataLabels": true, "gridlines": true, "minorGridlines": true, "xAxisTitle": "月", "yAxisTitle": "金額"}),
    )
    .unwrap();
    let bytes = save(&s);
    let xml = chart_xml(&bytes);
    assert!(xml.contains("<c:autoTitleDeleted val=\"0\"/>"), "{xml}");
    assert!(xml.contains("売上") && xml.contains("月") && xml.contains("金額"));
    assert!(xml.contains("<c:legendPos val=\"b\"/>"));
    assert!(xml.contains("<c:dLbls>"));
    assert!(xml.contains("<c:majorGridlines/>") && xml.contains("<c:minorGridlines"));
    let c = first_chart(&deckcraft_pptx::import(&bytes).unwrap());
    assert_eq!(c.title.as_deref(), Some("売上"));
    assert_eq!(c.legend.as_deref(), Some("b"));
    assert!(c.data_labels && c.gridlines && c.minor_gridlines);
    assert_eq!(c.axis_titles, (Some("月".into()), Some("金額".into())));

    // Turning elements off: no title (autoTitleDeleted), no legend, no axis titles.
    s.execute("chart.options", &json!({"title": null, "legend": null, "xAxisTitle": null, "yAxisTitle": null, "dataLabels": false})).unwrap();
    let xml = chart_xml(&save(&s));
    assert!(xml.contains("<c:autoTitleDeleted val=\"1\"/>"));
    assert!(!xml.contains("<c:legend>"));
    let c = first_chart(&deckcraft_pptx::import(&save(&s)).unwrap());
    assert_eq!((c.title, c.legend, c.axis_titles, c.data_labels), (None, None, (None, None), false));
}

#[test]
fn quick_layouts_set_their_elements() {
    let mut s = Session::with_new();
    s.execute("insert.chart", &json!({"type": "column"})).unwrap();
    s.execute("chart.quickLayout", &json!({"layout": 5})).unwrap();
    let c = first_chart(&deckcraft_pptx::import(&save(&s)).unwrap());
    assert!(c.title.is_some() && c.legend.is_none() && c.gridlines);
    assert!(c.axis_titles.0.is_some() && c.axis_titles.1.is_some());
    s.execute("chart.quickLayout", &json!({"layout": 2})).unwrap();
    let c = first_chart(&deckcraft_pptx::import(&save(&s)).unwrap());
    assert_eq!(c.legend.as_deref(), Some("t"));
    assert!(c.data_labels && !c.gridlines && c.axis_titles == (None, None));
    assert!(s.execute("chart.quickLayout", &json!({"layout": 99})).is_err());
}

fn media_session(video: bool) -> Session {
    let mut s = Session::with_new();
    let (cmd, name, data) = if video {
        ("insert.video", "clip.mp4", deckcraft_engine::cmd::base64_encode(b"\x00\x00\x00\x18ftypmp42not-a-real-video"))
    } else {
        ("insert.audio", "sound.wav", deckcraft_engine::cmd::base64_encode(b"RIFF\x24\x00\x00\x00WAVEfmt not-real"))
    };
    s.execute(cmd, &json!({"name": name, "data": data})).unwrap();
    s
}

fn first_clip(p: &deckcraft_model::Presentation) -> deckcraft_model::MediaClip {
    let mut found = None;
    deckcraft_model::walk(&p.slides[0].shapes, &mut |s, _| {
        if let ShapeKind::Media(m) = &s.kind {
            found.get_or_insert_with(|| m.clone());
        }
    });
    found.expect("a clip")
}

#[test]
fn media_playback_options_are_saved_in_the_timing_tree() {
    let mut s = media_session(true);
    s.execute(
        "media.options",
        &json!({"autoplay": true, "loop": true, "rewind": true, "acrossSlides": true, "hide": true, "fullScreen": true, "volume": 0.5}),
    )
    .unwrap();
    let bytes = save(&s);
    let xml = part(&bytes, "ppt/slides/slide1.xml");
    let node = &xml[xml.find("<p:video fullScrn=\"1\"><p:cMediaNode ").expect("the video's media node")..];
    let node = &node[..node.find("</p:cMediaNode>").unwrap()];
    for attr in ["vol=\"50000\"", "numSld=\"999\"", "showWhenStopped=\"0\"", "repeatCount=\"indefinite\"", "fill=\"remove\"", "display=\"0\""] {
        assert!(node.contains(attr), "{attr} in {node}");
    }
    // Start: Automatically is a Play effect before the first click.
    assert!(xml.contains("presetClass=\"mediacall\"") && xml.contains("nodeType=\"afterEffect\"") && xml.contains("cmd=\"playFrom(0.0)\""), "{xml}");
    let q = deckcraft_pptx::import(&bytes).unwrap();
    let m = first_clip(&q);
    assert!(m.autoplay && m.loop_play && m.rewind && m.play_across_slides && m.hide_while_not_playing && m.full_screen);
    assert!((m.volume - 0.5).abs() < 1e-9);
    assert!(q.slides[0].animations.is_empty(), "Start: Automatically comes back as the clip's option, not as an animation");
    // A second save writes the Play effect once.
    let again = deckcraft_pptx::export(&q).unwrap();
    assert_eq!(part(&again, "ppt/slides/slide1.xml").matches("playFrom(0.0)").count(), 1);
}

#[test]
fn defaults_and_a_muted_audio_clip() {
    let mut s = media_session(false);
    let xml = part(&save(&s), "ppt/slides/slide1.xml");
    // A clip with the default options needs no media node (PowerPoint plays it on click).
    assert!(!xml.contains("<p:cMediaNode"), "{xml}");
    assert!(!xml.contains("mediacall"), "On Click (the default) adds no effect");
    s.execute("media.options", &json!({"volume": 0.0})).unwrap();
    let bytes = save(&s);
    assert!(part(&bytes, "ppt/slides/slide1.xml").contains("<p:cMediaNode vol=\"0\" mute=\"1\">"));
    let m = first_clip(&deckcraft_pptx::import(&bytes).unwrap());
    assert_eq!(m.volume, 0.0);
    assert!(!m.autoplay && !m.loop_play && !m.rewind && !m.hide_while_not_playing);
}

#[test]
fn mark_as_final_is_a_custom_property() {
    let mut s = Session::with_new();
    s.execute("file.markFinal", &json!({})).unwrap();
    let bytes = save(&s);
    let custom = part(&bytes, "docProps/custom.xml");
    assert!(custom.contains("name=\"_MarkAsFinal\"") && custom.contains(">true</vt:bool>"), "{custom}");
    assert!(part(&bytes, "_rels/.rels").contains("relationships/custom-properties\" Target=\"docProps/custom.xml\""));
    assert!(part(&bytes, "[Content_Types].xml").contains("custom-properties+xml"));
    let q = deckcraft_pptx::import(&bytes).unwrap();
    assert!(q.props.mark_as_final);
    assert!(q.kept_parts.is_empty(), "the property was the part's only content");
    assert_eq!(DocLock::on_open(&q), Some(DocLock::Final));

    // Edit Anyway takes the mark off; the saved file has no custom properties left.
    s.execute("file.editAnyway", &json!({})).unwrap();
    assert!(!has_part(&save(&s), "docProps/custom.xml"));
}

#[test]
fn mark_as_final_joins_existing_custom_properties() {
    let mut p = deckcraft_model::defaults::new_presentation(None);
    p.kept_parts.push(KeptPart {
        name: "docProps/custom.xml".into(),
        content_type: "application/vnd.openxmlformats-officedocument.custom-properties+xml".into(),
        xml: r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/custom-properties" xmlns:vt="http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes"><property fmtid="{D5CDD505-2E9C-101B-9397-08002B2CF9AE}" pid="2" name="Dept"><vt:lpwstr>Sales</vt:lpwstr></property></Properties>"#
            .into(),
        rel_type: "http://schemas.openxmlformats.org/officeDocument/2006/relationships/custom-properties".into(),
        from_root: true,
    });
    p.props.mark_as_final = true;
    let bytes = deckcraft_pptx::export(&p).unwrap();
    let custom = part(&bytes, "docProps/custom.xml");
    assert!(custom.contains("name=\"Dept\"") && custom.contains("pid=\"3\" name=\"_MarkAsFinal\""), "{custom}");
    let q = deckcraft_pptx::import(&bytes).unwrap();
    assert!(q.props.mark_as_final);
    assert_eq!(q.kept_parts.len(), 1);
    assert!(q.kept_parts[0].xml.contains("Dept") && !q.kept_parts[0].xml.contains("_MarkAsFinal"));
    // Unmarked, the other property stays.
    let mut q = q;
    q.props.mark_as_final = false;
    let custom = part(&deckcraft_pptx::export(&q).unwrap(), "docProps/custom.xml");
    assert!(custom.contains("Dept") && !custom.contains("_MarkAsFinal"));
}

#[test]
fn the_password_to_modify_is_a_modify_verifier() {
    let mut s = Session::with_new();
    s.execute("file.setModifyPassword", &json!({"password": "progate"})).unwrap();
    let bytes = save(&s);
    let xml = part(&bytes, "ppt/presentation.xml");
    let at = xml.find("<p:modifyVerifier ").expect("modifyVerifier");
    let tag = &xml[at..at + xml[at..].find("/>").unwrap()];
    for attr in [
        "cryptProviderType=\"rsaAES\"",
        "cryptAlgorithmClass=\"hash\"",
        "cryptAlgorithmType=\"typeAny\"",
        "cryptAlgorithmSid=\"14\"",
        "spinCount=\"100000\"",
        "saltData=\"",
        "hashData=\"",
    ] {
        assert!(tag.contains(attr), "{tag}");
    }
    assert!(xml.find("</p:defaultTextStyle>").unwrap() < at, "after defaultTextStyle");
    assert!(!xml.contains("password") && !xml.contains("progate"), "never the password itself");
    let q = deckcraft_pptx::import(&bytes).unwrap();
    let v = q.modify_verifier.clone().expect("verifier read back");
    assert_eq!(Some(&v), s.doc().unwrap().doc.modify_verifier.as_ref());
    assert!(deckcraft_engine::cmd::protect::verify("progate", &v));
    assert!(!deckcraft_engine::cmd::protect::verify("Progate", &v));
    assert_eq!(DocLock::on_open(&q), Some(DocLock::Password));

    // Removing the password removes the element.
    s.execute("file.setModifyPassword", &json!({"password": ""})).unwrap();
    assert!(!part(&save(&s), "ppt/presentation.xml").contains("modifyVerifier"));
}

#[test]
fn the_standard_algorithm_name_form_is_read_too() {
    let mut s = Session::with_new();
    s.execute("file.setModifyPassword", &json!({"password": "x"})).unwrap();
    let bytes = save(&s);
    let xml = part(&bytes, "ppt/presentation.xml");
    let v = s.doc().unwrap().doc.modify_verifier.clone().unwrap();
    let at = xml.find("<p:modifyVerifier ").unwrap();
    let end = at + xml[at..].find("/>").unwrap() + 2;
    let other = format!(
        "{}<p:modifyVerifier algorithmName=\"SHA-512\" hashValue=\"{}\" saltValue=\"{}\" spinValue=\"{}\"/>{}",
        &xml[..at],
        v.hash,
        v.salt,
        v.spin_count,
        &xml[end..]
    );
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(&bytes[..])).unwrap();
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for i in 0..z.len() {
        let mut f = z.by_index(i).unwrap();
        let name = f.name().to_string();
        let mut data = vec![];
        f.read_to_end(&mut data).unwrap();
        out.start_file(name.clone(), zip::write::SimpleFileOptions::default()).unwrap();
        std::io::Write::write_all(&mut out, if name == "ppt/presentation.xml" { other.as_bytes() } else { &data }).unwrap();
    }
    let rewritten = out.finish().unwrap().into_inner();
    let q = deckcraft_pptx::import(&rewritten).unwrap();
    assert_eq!(q.modify_verifier, Some(v));
}

#[test]
fn document_inspector_removals_are_saved() {
    let mut s = Session::with_new();
    s.execute("slide.new", &json!({})).unwrap();
    s.execute("slide.notes", &json!({"text": "話すこと"})).unwrap();
    s.execute("comment.add", &json!({"text": "要確認", "author": "Taro"})).unwrap();
    s.execute("file.properties", &json!({"author": "Taro", "company": "Progate"})).unwrap();
    s.execute("shape.insert", &json!({"preset": "rect", "rect": [-400, 20, 100, 100]})).unwrap();
    s.execute("slide.new", &json!({})).unwrap();
    s.execute("slide.hide", &json!({})).unwrap();
    let before = save(&s);
    assert!(has_part(&before, "ppt/notesSlides/notesSlide2.xml") || has_part(&before, "ppt/notesSlides/notesSlide1.xml"));
    let v = s.execute("file.inspect", &json!({})).unwrap();
    assert_eq!(
        (v["comments"].as_u64(), v["notes"].as_u64(), v["hiddenSlides"].as_u64(), v["offSlide"].as_u64()),
        (Some(1), Some(1), Some(1), Some(1))
    );
    for kind in deckcraft_engine::cmd::protect::INSPECT_KINDS {
        s.execute("file.inspectRemove", &json!({"kind": kind})).unwrap();
    }
    let bytes = save(&s);
    let q = deckcraft_pptx::import(&bytes).unwrap();
    assert_eq!(q.slides.len(), 2, "the hidden slide is gone");
    assert!(q.slides.iter().all(|sl| sl.comments.is_empty() && sl.notes.is_empty() && !sl.hidden));
    assert!(q.props.author.is_empty() && q.props.company.is_empty());
    let core = part(&bytes, "docProps/core.xml");
    assert!(!core.contains("Taro"), "{core}");
    assert!(!part(&bytes, "docProps/app.xml").contains("Progate"));
    let z = zip::ZipArchive::new(std::io::Cursor::new(&bytes[..])).unwrap();
    assert!(!z.file_names().any(|n| n.starts_with("ppt/notesSlides/") || n.starts_with("ppt/comments")), "no notes or comment parts");
    let slide2 = part(&bytes, "ppt/slides/slide2.xml");
    assert!(!slide2.contains("<a:off x=\"-"), "the off-slide shape is gone");
}

#[test]
fn series_and_point_colours_are_saved_in_chart_sppr() {
    let mut s = Session::with_new();
    s.execute("insert.chart", &json!({"type": "column"})).unwrap();
    s.execute("chart.format", &json!({"series": 0, "fill": "#FF0000"})).unwrap();
    s.execute("chart.format", &json!({"series": 1, "point": 2, "fill": "#00B050"})).unwrap();
    let bytes = save(&s);
    let xml = chart_xml(&bytes);
    let ser0 = &xml[xml.find("<c:ser>").unwrap()..];
    assert!(ser0[..ser0.find("</c:ser>").unwrap()].contains("<a:srgbClr val=\"FF0000\"/>"), "{xml}");
    assert!(xml.contains("<c:dPt><c:idx val=\"2\"/>") && xml.contains("00B050"), "{xml}");
    let c = first_chart(&deckcraft_pptx::import(&bytes).unwrap());
    assert!(c.series[0].fill.is_some());
    assert_eq!(c.series[1].point_fills.len(), 1);
    assert_eq!(c.series[1].point_fills[0].0, 2);
    // Deleting the first series keeps the second one's point colour (from: 1).
    let cats = c.categories.clone();
    s.execute("chart.data", &json!({"categories": cats, "series": [{"name": "B", "values": [1, 2, 3, 4], "from": 1}]})).unwrap();
    let c = first_chart(&deckcraft_pptx::import(&save(&s)).unwrap());
    assert_eq!(c.series.len(), 1);
    assert_eq!(c.series[0].point_fills.first().map(|p| p.0), Some(2));
}

#[test]
fn the_view_is_saved_as_last_view() {
    let mut s = Session::with_new();
    s.execute("view.mode", &json!({"view": "sorter"})).unwrap();
    assert!(!s.doc().unwrap().is_dirty(), "switching views doesn't edit the presentation");
    let bytes = save(&s);
    assert!(part(&bytes, "ppt/viewProps.xml").contains("lastView=\"sldSorterView\""));
    assert_eq!(deckcraft_pptx::import(&bytes).unwrap().last_view.as_deref(), Some("sldSorterView"));
    s.execute("view.mode", &json!({"view": "outline"})).unwrap();
    assert!(part(&save(&s), "ppt/viewProps.xml").contains("lastView=\"outlineView\""));
    s.execute("view.mode", &json!({"view": "normal"})).unwrap();
    assert!(!part(&save(&s), "ppt/viewProps.xml").contains("lastView"));
}

#[test]
fn master_title_formatting_goes_to_title_style() {
    let mut s = Session::with_new();
    s.execute("view.slideMaster", &json!({})).unwrap();
    let title = s.doc().unwrap().shapes().iter().find(|x| x.ph_type().is_some_and(|k| k.is_title())).unwrap().id;
    s.execute("edit.select", &json!({"ids": [title.0]})).unwrap();
    s.execute("format.bold", &json!({})).unwrap();
    s.execute("format.size", &json!({"size": 50})).unwrap();
    let xml = part(&save(&s), "ppt/slideMasters/slideMaster1.xml");
    let ts = &xml[xml.find("<p:titleStyle>").unwrap()..xml.find("</p:titleStyle>").unwrap()];
    assert!(ts.contains("b=\"1\"") && ts.contains("sz=\"5000\""), "{ts}");
}

#[test]
fn summary_zoom_makes_its_slide_and_sections() {
    let mut s = Session::with_new();
    for t in ["A", "B", "C"] {
        s.execute("slide.new", &json!({"title": t})).unwrap();
    }
    s.execute("insert.zoom", &json!({"kind": "summary", "slides": [1, 3], "title": "サマリー", "sectionName": "サマリー セクション"})).unwrap();
    let q = deckcraft_pptx::import(&save(&s)).unwrap();
    assert!(q.slides.iter().any(|sl| sl.title() == "サマリー"));
    let names: Vec<&str> = q.sections.iter().map(|x| x.name.as_str()).collect();
    assert_eq!(names, ["サマリー セクション", "A", "C"]);
}

#[test]
fn ink_strokes_from_the_cli_are_saved() {
    let mut s = Session::with_new();
    s.execute("draw.stroke", &json!({"points": [[100, 100], [200, 150], [300, 120]], "color": "#FF0000"})).unwrap();
    let xml = part(&save(&s), "ppt/slides/slide1.xml");
    assert!(xml.contains("name=\"Ink 1\"") || xml.contains("<a:custGeom>"), "{xml}");
    assert!(xml.contains("FF0000"));
}

#[test]
fn notes_and_handouts_header_footer_is_saved_on_their_masters() {
    let mut s = Session::with_new();
    s.execute("slide.notes", &json!({"text": "メモ"})).unwrap();
    s.execute(
        "design.notesHeaderFooter",
        &json!({"header": true, "headerText": "社外秘", "footer": true, "footerText": "Progate", "pageNumber": true, "date": false}),
    )
    .unwrap();
    let bytes = save(&s);
    let nm = part(&bytes, "ppt/notesMasters/notesMaster1.xml");
    assert!(nm.contains("社外秘") && nm.contains("Progate") && nm.contains("type=\"hdr\"") && nm.contains("type=\"sldNum\""), "{nm}");
    assert!(!nm.contains("type=\"dt\""), "the date was turned off");
    let hm = part(&bytes, "ppt/handoutMasters/handoutMaster1.xml");
    assert!(hm.contains("社外秘") && hm.contains("Progate"), "{hm}");
}

#[test]
fn a_reply_can_be_deleted() {
    let mut s = Session::with_new();
    s.execute("comment.add", &json!({"text": "確認してください", "author": "A"})).unwrap();
    s.execute("comment.reply", &json!({"index": 0, "text": "了解"})).unwrap();
    s.execute("comment.reply", &json!({"index": 0, "text": "完了"})).unwrap();
    s.execute("comment.deleteReply", &json!({"index": 0, "reply": 0})).unwrap();
    let q = deckcraft_pptx::import(&save(&s)).unwrap();
    let c = &q.slides[0].comments[0];
    assert_eq!(c.replies.len(), 1);
    assert_eq!(c.replies[0].text, "完了");
}

#[test]
fn a_line_series_colour_is_its_line() {
    let mut s = Session::with_new();
    s.execute("insert.chart", &json!({"type": "line"})).unwrap();
    s.execute("chart.format", &json!({"series": 0, "fill": "#C00000"})).unwrap();
    let xml = chart_xml(&save(&s));
    let ser = &xml[xml.find("<c:ser>").unwrap()..];
    let ser = &ser[..ser.find("</c:ser>").unwrap()];
    assert!(ser.contains("<a:ln") && ser[ser.find("<a:ln").unwrap()..].contains("C00000"), "{ser}");
}

#[test]
fn a_master_picture_keeps_its_proportions_when_the_slide_size_changes() {
    let mut s = Session::with_new();
    s.execute("view.slideMaster", &json!({})).unwrap();
    let png = {
        let img = image::RgbImage::from_pixel(10, 10, image::Rgb([200, 0, 0]));
        let mut out = std::io::Cursor::new(vec![]);
        image::DynamicImage::ImageRgb8(img).write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    };
    s.execute("insert.picture", &json!({"name": "logo.png", "data": deckcraft_engine::cmd::base64_encode(&png), "rect": [800, 20, 100, 100]}))
        .unwrap();
    s.execute("view.closeMaster", &json!({})).unwrap();
    s.execute("design.slideSize", &json!({"w": 720, "h": 540})).unwrap();
    let m = &s.doc().unwrap().doc.masters[0];
    let pic = m.shapes.iter().find(|x| matches!(x.kind, ShapeKind::Picture { .. })).unwrap();
    let x = pic.xfrm.unwrap();
    assert!((x.w - x.h).abs() < 0.01, "still square: {x:?}");
}

#[test]
fn outline_text_takes_its_levels_from_tabs_only() {
    let mut s = Session::with_new();
    s.execute("slide.new", &json!({"layout": "titleAndContent", "body": "A\n\tB\n\tC"})).unwrap();
    let body = s
        .doc()
        .unwrap()
        .current_slide()
        .unwrap()
        .shapes
        .iter()
        .find(|x| x.ph_type() == Some(deckcraft_model::PhType::Body) || x.ph_type() == Some(deckcraft_model::PhType::Obj))
        .unwrap()
        .id;
    // B is promoted to the first level and a line goes in above C.
    s.execute("text.set", &json!({"id": body.0, "text": "A\nB\nnew\n\tC", "outline": true})).unwrap();
    let levels: Vec<u8> = s
        .doc()
        .unwrap()
        .current_slide()
        .unwrap()
        .shapes
        .iter()
        .find(|x| x.id == body)
        .unwrap()
        .text
        .as_ref()
        .unwrap()
        .paragraphs
        .iter()
        .map(|p| p.level)
        .collect();
    assert_eq!(levels, [0, 0, 0, 1]);
}
