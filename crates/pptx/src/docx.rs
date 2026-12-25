//! The outline of a Word document (WordprocessingML): its headings, for Slides from Outline.
//!
//! Only `word/document.xml` and `word/styles.xml` are read. A paragraph's outline level is its own
//! `w:outlineLvl`, else the one its style has or inherits, else the number in a built-in
//! `heading N` style name.

use std::collections::HashMap;

use crate::PptxError;
use crate::opc::Package;
use crate::xml::{El, MAX_DEPTH, Node};

/// Most lines an outline may have, so a hostile document can't make endless slides.
const MAX_LINES: usize = 20_000;
/// `w:basedOn` steps followed before a style chain is taken for a loop.
const MAX_CHAIN: usize = 32;
/// `w:outlineLvl` of body text (ECMA-376 17.3.1.20).
const BODY_LEVEL: u8 = 9;

#[derive(Default)]
struct Style {
    level: Option<u8>,
    based_on: Option<String>,
}

fn level_of(ppr: Option<&El>) -> Option<u8> {
    ppr?.child_val("outlineLvl")?.trim().parse::<u8>().ok().map(|v| v.min(BODY_LEVEL))
}

/// The level in a built-in heading's name: `heading 1` is level 0.
fn heading_name(name: &str) -> Option<u8> {
    let n = name.trim().to_ascii_lowercase().strip_prefix("heading ")?.trim().parse::<u8>().ok()?;
    (1..=9).contains(&n).then(|| n - 1)
}

fn read_styles(pkg: &Package, part: &str) -> HashMap<String, Style> {
    let Some(doc) = pkg.xml(part) else { return HashMap::new() };
    doc.root
        .children_named("style")
        .filter_map(|s| {
            let level = level_of(s.child("pPr")).or_else(|| s.child_val("name").and_then(heading_name));
            Some((s.attr("styleId")?.to_string(), Style { level, based_on: s.child_val("basedOn").map(str::to_string) }))
        })
        .collect()
}

fn style_level(styles: &HashMap<String, Style>, id: Option<&str>) -> Option<u8> {
    let mut at = id;
    for _ in 0..MAX_CHAIN {
        let s = styles.get(at?)?;
        if s.level.is_some() {
            return s.level;
        }
        at = s.based_on.as_deref();
    }
    None
}

/// The paragraph's visible text. Deleted text and field codes are left out; tabs and breaks
/// become spaces, because a slide title or bullet is one line.
fn paragraph_text(e: &El, out: &mut String, depth: usize) {
    if depth > MAX_DEPTH {
        return;
    }
    for c in e.elements() {
        match c.local() {
            "t" => c.children.iter().for_each(|n| {
                if let Node::Text(t) = n {
                    out.push_str(t);
                }
            }),
            "tab" | "br" | "cr" => out.push(' '),
            "noBreakHyphen" => out.push('-'),
            // A text box anchored in the paragraph, and the reading of a ruby base, are other text.
            // Of `mc:AlternateContent` only the Fallback is read: a new emoji is plain text there
            "pPr" | "rPr" | "del" | "moveFrom" | "instrText" | "delText" | "drawing" | "pict" | "Choice" | "rt" => {}
            _ => paragraph_text(c, out, depth + 1),
        }
    }
}

fn paragraphs<'a>(e: &'a El, out: &mut Vec<&'a El>, depth: usize) {
    if depth > MAX_DEPTH {
        return;
    }
    for c in e.elements() {
        match c.local() {
            "p" => out.push(c),
            // Block containers; tables hold no outline
            "sdt" | "sdtContent" | "customXml" | "ins" | "moveTo" => paragraphs(c, out, depth + 1),
            _ => {}
        }
    }
}

/// The document's outline as (level, text), level 0 for Heading 1. Body text is left out. A
/// document without headings gives every paragraph at level 0, as PowerPoint does. The shallowest
/// heading counts as level 0, and so does the first line, so that no heading is without a slide.
pub fn docx_outline(bytes: &[u8]) -> Result<Vec<(u8, String)>, PptxError> {
    let pkg = Package::open(bytes)?;
    let part = pkg.rels("").first_of("officeDocument").map(|r| r.target.clone()).unwrap_or_else(|| "word/document.xml".into());
    let doc = pkg.xml(&part).filter(|d| d.root.is("document")).ok_or_else(|| PptxError::Unsupported("not a Word document".into()))?;
    let styles_part = pkg.rels(&part).first_of("styles").map(|r| r.target.clone()).unwrap_or_else(|| "word/styles.xml".into());
    let styles = read_styles(&pkg, &styles_part);
    let mut ps = vec![];
    if let Some(body) = doc.root.child("body") {
        paragraphs(body, &mut ps, 0);
    }
    let lines: Vec<(Option<u8>, String)> = ps
        .into_iter()
        .filter_map(|p| {
            let mut text = String::new();
            paragraph_text(p, &mut text, 0);
            let text = text.trim();
            let ppr = p.child("pPr");
            let level = level_of(ppr).or_else(|| style_level(&styles, ppr.and_then(|x| x.child_val("pStyle")))).filter(|l| *l < BODY_LEVEL);
            (!text.is_empty()).then(|| (level, text.to_string()))
        })
        .collect();
    let headed = lines.iter().any(|(l, _)| l.is_some());
    let top = lines.iter().filter_map(|(l, _)| *l).min().unwrap_or(0);
    let mut out: Vec<(u8, String)> = lines
        .into_iter()
        .filter_map(|(l, t)| match (headed, l) {
            (true, None) => None,
            (_, l) => Some((l.unwrap_or(top) - top, t)),
        })
        .take(MAX_LINES)
        .collect();
    if let Some(first) = out.first_mut() {
        first.0 = 0;
    }
    Ok(out)
}
