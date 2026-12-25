//! Reading a Word document's outline, from documents built in code.

use std::io::Write;

use deckcraft_pptx::docx_outline;

const NS: &str = "xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"";

fn docx(styles: &str, body: &str) -> Vec<u8> {
    let rel = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let rels = "http://schemas.openxmlformats.org/package/2006/relationships";
    let parts = [
        ("[Content_Types].xml", "<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"/>".to_string()),
        (
            "_rels/.rels",
            format!(
                "<Relationships xmlns=\"{rels}\"><Relationship Id=\"r1\" Type=\"{rel}/officeDocument\" Target=\"word/document.xml\"/></Relationships>"
            ),
        ),
        (
            "word/_rels/document.xml.rels",
            format!("<Relationships xmlns=\"{rels}\"><Relationship Id=\"r1\" Type=\"{rel}/styles\" Target=\"styles.xml\"/></Relationships>"),
        ),
        ("word/styles.xml", format!("<w:styles {NS}>{styles}</w:styles>")),
        ("word/document.xml", format!("<w:document {NS}><w:body>{body}</w:body></w:document>")),
    ];
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
    for (name, text) in parts {
        z.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(text.as_bytes()).unwrap();
    }
    z.finish().unwrap().into_inner()
}

fn para(style: &str, text: &str) -> String {
    format!("<w:p><w:pPr><w:pStyle w:val=\"{style}\"/></w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>")
}

fn outline(styles: &str, body: &str) -> Vec<(u8, String)> {
    docx_outline(&docx(styles, body)).unwrap()
}

fn lines(v: &[(u8, &str)]) -> Vec<(u8, String)> {
    v.iter().map(|(l, t)| (*l, t.to_string())).collect()
}

#[test]
fn headings_give_levels_and_body_text_is_left_out() {
    // Localized style ids: only the name and the outline level say what they are
    let styles = "<w:style w:styleId=\"1\"><w:name w:val=\"heading 1\"/></w:style>\
        <w:style w:styleId=\"2\"><w:name w:val=\"Section\"/><w:pPr><w:outlineLvl w:val=\"1\"/></w:pPr></w:style>\
        <w:style w:styleId=\"2a\"><w:name w:val=\"Section red\"/><w:basedOn w:val=\"2\"/></w:style>\
        <w:style w:styleId=\"a\"><w:name w:val=\"Normal\"/></w:style>";
    let body = [para("1", "Plan"), para("a", "Some body text"), para("2", "Buy tiles"), para("2a", "Paint"), para("1", "Costs")].concat();
    assert_eq!(outline(styles, &body), lines(&[(0, "Plan"), (1, "Buy tiles"), (1, "Paint"), (0, "Costs")]));
}

#[test]
fn a_paragraphs_own_level_wins_and_text_level_is_body() {
    let styles = "<w:style w:styleId=\"1\"><w:name w:val=\"heading 1\"/></w:style>";
    let body = "<w:p><w:pPr><w:outlineLvl w:val=\"0\"/></w:pPr><w:r><w:t>Direct</w:t></w:r></w:p>\
        <w:p><w:pPr><w:pStyle w:val=\"1\"/><w:outlineLvl w:val=\"9\"/></w:pPr><w:r><w:t>Looks like a heading</w:t></w:r></w:p>";
    assert_eq!(outline(styles, body), lines(&[(0, "Direct")]));
}

#[test]
fn deleted_text_and_field_codes_are_not_read() {
    let styles = "<w:style w:styleId=\"1\"><w:name w:val=\"heading 1\"/></w:style>";
    let body = "<w:p><w:pPr><w:pStyle w:val=\"1\"/></w:pPr><w:del><w:r><w:delText>Old</w:delText></w:r></w:del>\
        <w:ins><w:r><w:t>New</w:t></w:r></w:ins><w:r><w:tab/><w:instrText>PAGE</w:instrText><w:t>title</w:t></w:r></w:p>\
        <w:p><w:pPr><w:pStyle w:val=\"1\"/></w:pPr></w:p>";
    assert_eq!(outline(styles, body), lines(&[(0, "New title")]));
}

#[test]
fn without_headings_every_paragraph_is_a_title() {
    assert_eq!(outline("", &[para("a", "One"), para("a", "Two")].concat()), lines(&[(0, "One"), (0, "Two")]));
}

#[test]
fn a_style_loop_ends_and_other_packages_are_refused() {
    let styles = "<w:style w:styleId=\"x\"><w:basedOn w:val=\"y\"/></w:style><w:style w:styleId=\"y\"><w:basedOn w:val=\"x\"/></w:style>";
    assert_eq!(outline(styles, &para("x", "Loop")), lines(&[(0, "Loop")]));
    assert!(docx_outline(b"not a zip").is_err());
    let deck = deckcraft_pptx::export(&deckcraft_engine::Session::with_new().doc().unwrap().doc).unwrap();
    assert!(docx_outline(&deck).is_err(), "a presentation is not a Word document");
}

const HEADINGS: &str = "<w:style w:styleId=\"1\"><w:name w:val=\"heading 1\"/></w:style>\
    <w:style w:styleId=\"2\"><w:name w:val=\"heading 2\"/></w:style>\
    <w:style w:styleId=\"3\"><w:name w:val=\"heading 3\"/></w:style>";

#[test]
fn a_document_without_heading_1_starts_slides_at_its_shallowest_heading() {
    let body = [para("2", "Plan"), para("3", "Tiles"), para("2", "Costs")].concat();
    assert_eq!(outline(HEADINGS, &body), lines(&[(0, "Plan"), (1, "Tiles"), (0, "Costs")]));
}

#[test]
fn a_deeper_heading_before_the_first_heading_1_is_kept_as_a_title() {
    let body = [para("2", "Preface"), para("2", "Thanks"), para("1", "Plan"), para("2", "Tiles")].concat();
    assert_eq!(outline(HEADINGS, &body), lines(&[(0, "Preface"), (1, "Thanks"), (0, "Plan"), (1, "Tiles")]));
}

#[test]
fn headings_after_very_many_body_paragraphs_are_read() {
    let body = [para("1", "Start"), para("a", "text").repeat(20_001), para("1", "End")].concat();
    assert_eq!(outline(HEADINGS, &body), lines(&[(0, "Start"), (0, "End")]));
}

#[test]
fn an_emoji_is_read_from_the_fallback_and_a_text_box_is_not() {
    let body = "<w:p xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\"><w:pPr><w:pStyle w:val=\"1\"/></w:pPr>\
        <w:r><w:t>Party </w:t></w:r>\
        <w:r><mc:AlternateContent><mc:Choice Requires=\"w16se\"><w:sym/></mc:Choice><mc:Fallback><w:t>🎉</w:t></mc:Fallback></mc:AlternateContent></w:r>\
        <w:r><mc:AlternateContent><mc:Choice Requires=\"wps\"><w:drawing><w:t>Box</w:t></w:drawing></mc:Choice>\
        <mc:Fallback><w:pict><w:t>Box</w:t></w:pict></mc:Fallback></mc:AlternateContent></w:r></w:p>";
    assert_eq!(outline(HEADINGS, body), lines(&[(0, "Party 🎉")]));
}
