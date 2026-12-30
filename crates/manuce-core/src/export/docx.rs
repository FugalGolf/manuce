//! Export Word (.docx), pour envoyer le texte à un correcteur ou un éditeur.
//!
//! Le fichier garde tout ce que Manuce sait du texte : titres de chapitre
//! (style « Titre 1 », un chapitre par page), sous-titres, intertitres,
//! citations, centrage, changements de scène, italique, gras, petites
//! capitales, liens, images légendées et **vraies notes de bas de page Word**. Il est fait pour
//! revenir : réimporté dans Manuce après corrections, il redonne exactement les
//! mêmes sections et les mêmes blocs (voir le test `round_trip`).
//!
//! Le texte est exporté tel que tapé (la typographie automatique s'applique
//! à l'export EPUB et PDF, pas ici) : le correcteur voit ce que l'auteur a écrit.

use std::collections::BTreeMap;
use std::io::{Cursor, Write};
use std::path::Path;

use zip::CompressionMethod;
use zip::write::SimpleFileOptions;

use super::epub::esc;
use super::prepare::section_label;
use crate::Error;
use crate::images::{ImageInfo, read_image};
use crate::import::structure::classify_title;
use crate::model::{
    Align, Block, Book, Chapter, ChapterKind, Inline, Link, Origin, Picture, Signature, Source, primary_language,
    section_numbers,
};
use crate::reimport::{file_modified_ms, fingerprint, fnv1a32, start_of};

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const WP: &str = "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing";
const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const PIC: &str = "http://schemas.openxmlformats.org/drawingml/2006/picture";
const IMAGE_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image";
const HYPERLINK_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink";

/// Ce qui s'accumule pendant l'écriture : liens (relations) et notes.
struct Parts<'a> {
    book: &'a Book,
    links: BTreeMap<String, String>, // adresse → rId
    notes: Vec<String>,              // XML des notes, dans l'ordre (id = indice + 1)
    images: Vec<EmbeddedImage>,      // une fois chacune (rIdImage + indice + 1)
    placed: usize,                   // images placées dans le texte
}

pub(super) struct EmbeddedImage {
    path: String,
    pub data: Vec<u8>,
    pub info: ImageInfo,
}

impl EmbeddedImage {
    /// Nom du fichier dans l'archive.
    pub fn file_name(&self, index: usize) -> String {
        format!("image{}.{}", index + 1, self.info.format.extension())
    }

    /// Taille dans la page (en EMU, 360 000 par centimètre) d'une image qui
    /// occupe `percent` de la largeur du texte. Une image très haute est
    /// réduite pour tenir sur la page, avec sa légende.
    pub fn size(&self, percent: u8, (text_width, text_height): (u32, u32)) -> (u64, u64) {
        let (w, h) = (u64::from(self.info.width.max(1)), u64::from(self.info.height.max(1)));
        let cx = u64::from(text_width) * 635 * u64::from(percent.clamp(10, 100)) / 100;
        let room = u64::from(text_height.saturating_sub(1200)) * 635;
        if cx * h / w > room { (room * w / h, room) } else { (cx, cx * h / w) }
    }
}

/// Lit une image si elle n'est pas déjà dans la liste ; renvoie son rang.
pub(super) fn embed(images: &mut Vec<EmbeddedImage>, path: &str) -> Result<usize, Error> {
    if let Some(index) = images.iter().position(|i| i.path == path) {
        return Ok(index);
    }
    let (data, info) = read_image(path).map_err(Error::Picture)?;
    images.push(EmbeddedImage { path: path.to_string(), data, info });
    Ok(images.len() - 1)
}

/// L'adresse d'un lien. Un lien boutique prend son adresse par défaut
/// (ou, à défaut, la première adresse de boutique) : le correcteur voit où il mène.
pub(super) fn link_url(book: &Book, link: &Link) -> Option<String> {
    match link {
        Link::Url(u) => Some(u.trim().to_string()).filter(|u| !u.is_empty()),
        Link::Store { store } => book.store_links.iter().find(|l| &l.id == store).and_then(|l| {
            Some(l.default_url.trim())
                .filter(|u| !u.is_empty())
                .or_else(|| l.urls.values().map(|u| u.trim()).find(|u| !u.is_empty()))
                .map(str::to_string)
        }),
    }
}

/// Page du document et zone de texte (largeur, hauteur), en vingtièmes de point :
/// A4 (ou Lettre en anglais américain), marges de 2,5 cm, confortable pour corriger.
pub(super) fn page_size(book: &Book) -> ((u32, u32), (u32, u32)) {
    let letter = matches!(book.metadata.language.as_str(), "en" | "en-US");
    let (w, h) = if letter { (12240, 15840) } else { (11906, 16838) };
    ((w, h), (w - 2 * MARGIN, h - 2 * MARGIN))
}

pub(super) const MARGIN: u32 = 1418;

/// Langue complète du document (`fr` → `fr-FR`).
pub(super) fn language_tag(language: &str) -> String {
    match language {
        "fr" => "fr-FR",
        "en" => "en-US",
        "de" => "de-DE",
        "es" => "es-ES",
        "it" => "it-IT",
        other => other,
    }
    .to_string()
}

impl Parts<'_> {
    fn link_id(&mut self, url: &str) -> String {
        let next = format!("rIdLink{}", self.links.len() + 1);
        self.links.entry(url.to_string()).or_insert(next).clone()
    }
}

fn run(text: &str, italic: bool, bold: bool, small_caps: bool, style: Option<&str>) -> String {
    let mut rpr = String::new();
    if let Some(s) = style {
        rpr.push_str(&format!("<w:rStyle w:val=\"{s}\"/>"));
    }
    if bold {
        rpr.push_str("<w:b/>");
    }
    if italic {
        rpr.push_str("<w:i/>");
    }
    if small_caps {
        rpr.push_str("<w:smallCaps/>");
    }
    let rpr = if rpr.is_empty() { String::new() } else { format!("<w:rPr>{rpr}</w:rPr>") };
    // Les tabulations ont leur propre élément.
    let mut body = String::new();
    for (i, part) in text.split('\t').enumerate() {
        if i > 0 {
            body.push_str("<w:tab/>");
        }
        if !part.is_empty() {
            body.push_str(&format!("<w:t xml:space=\"preserve\">{}</w:t>", esc(part)));
        }
    }
    format!("<w:r>{rpr}{body}</w:r>")
}

fn runs(inlines: &[Inline], parts: &mut Parts, in_note: bool) -> String {
    let mut out = String::new();
    for inline in inlines {
        match inline {
            Inline::Break => out.push_str("<w:r><w:br/></w:r>"),
            Inline::Text { text, italic, bold, small_caps, link, .. } => {
                let url = link.as_ref().and_then(|l| link_url(parts.book, l));
                match url {
                    Some(url) => {
                        let id = parts.link_id(&url);
                        out.push_str(&format!(
                            "<w:hyperlink r:id=\"{id}\">{}</w:hyperlink>",
                            run(text, *italic, *bold, *small_caps, Some("Hyperlink"))
                        ));
                    }
                    None => out.push_str(&run(text, *italic, *bold, *small_caps, None)),
                }
            }
            Inline::Note { inlines } if !in_note => {
                let id = parts.notes.len() + 1;
                let body = runs(inlines, parts, true);
                parts.notes.push(format!(
                    "<w:footnote w:id=\"{id}\"><w:p><w:pPr><w:pStyle w:val=\"FootnoteText\"/></w:pPr>\
                     <w:r><w:rPr><w:rStyle w:val=\"FootnoteReference\"/></w:rPr><w:footnoteRef/></w:r>\
                     <w:r><w:t xml:space=\"preserve\"> </w:t></w:r>{body}</w:p></w:footnote>"
                ));
                out.push_str(&format!(
                    "<w:r><w:rPr><w:rStyle w:val=\"FootnoteReference\"/></w:rPr><w:footnoteReference w:id=\"{id}\"/></w:r>"
                ));
            }
            Inline::Note { .. } => {}
        }
    }
    out
}

/// Une image centrée, à la largeur choisie dans Manuce, suivie de sa légende.
fn picture(p: &Picture, parts: &mut Parts, text_area: (u32, u32)) -> Result<String, Error> {
    let index = embed(&mut parts.images, &p.path)?;
    parts.placed += 1;
    let (cx, cy) = parts.images[index].size(p.width, text_area);
    let (n, id) = (parts.placed, index + 1);
    let alt = esc(p.alt.as_deref().unwrap_or_default().trim());
    let drawing = format!(
        "<w:r><w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\">\
         <wp:extent cx=\"{cx}\" cy=\"{cy}\"/><wp:docPr id=\"{n}\" name=\"Image {n}\" descr=\"{alt}\"/>\
         <a:graphic xmlns:a=\"{A}\"><a:graphicData uri=\"{PIC}\"><pic:pic xmlns:pic=\"{PIC}\">\
         <pic:nvPicPr><pic:cNvPr id=\"{n}\" name=\"Image {n}\"/><pic:cNvPicPr/></pic:nvPicPr>\
         <pic:blipFill><a:blip r:embed=\"rIdImage{id}\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill>\
         <pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm>\
         <a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic>\
         </wp:inline></w:drawing></w:r>"
    );
    let mut out = paragraph(Some("Picture"), None, &drawing);
    if let Some(caption) = p.caption.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
        out.push_str(&paragraph(Some("Caption"), None, &run(caption, false, false, false, None)));
    }
    Ok(out)
}

fn paragraph(style: Option<&str>, align: Option<&str>, body: &str) -> String {
    let mut ppr = String::new();
    if let Some(s) = style {
        ppr.push_str(&format!("<w:pStyle w:val=\"{s}\"/>"));
    }
    if let Some(a) = align {
        ppr.push_str(&format!("<w:jc w:val=\"{a}\"/>"));
    }
    let ppr = if ppr.is_empty() { String::new() } else { format!("<w:pPr>{ppr}</w:pPr>") };
    format!("<w:p>{ppr}{body}</w:p>\n")
}

/// Le titre de section tel que Manuce le reconnaîtra au réimport.
pub(super) fn heading_text(ch: &Chapter, number: Option<u32>, lang: &str) -> String {
    let fr = lang == "fr";
    if let Some(n) = number {
        let label = section_label(ch.kind, n, lang);
        let sep = if fr { " : " } else { ": " };
        return match ch.title.as_deref().filter(|t| !t.trim().is_empty()) {
            Some(t) => format!("{label}{sep}{}", t.trim()),
            None => label,
        };
    }
    if let Some(t) = ch.title.as_deref().filter(|t| !t.trim().is_empty()) {
        return t.trim().to_string();
    }
    let (f, e) = match ch.kind {
        ChapterKind::Dedication => ("Dédicace", "Dedication"),
        ChapterKind::Epigraph => ("Épigraphe", "Epigraph"),
        ChapterKind::Foreword => ("Avant-propos", "Foreword"),
        ChapterKind::Preface => ("Préface", "Preface"),
        ChapterKind::Afterword => ("Postface", "Afterword"),
        ChapterKind::Acknowledgments => ("Remerciements", "Acknowledgments"),
        ChapterKind::AboutAuthor => ("À propos de l'auteur", "About the Author"),
        ChapterKind::AlsoBy => ("Du même auteur", "Also by the Author"),
        ChapterKind::Chapter | ChapterKind::Part | ChapterKind::Volume => ("Sans titre", "Untitled"),
    };
    (if fr { f } else { e }).to_string()
}

fn document_xml(book: &Book, parts: &mut Parts) -> Result<String, Error> {
    let ((w, h), text_area) = page_size(book);
    let m = &book.metadata;
    let lang = primary_language(&m.language);
    let mut body = String::new();
    if !m.title.trim().is_empty() {
        body.push_str(&paragraph(Some("Title"), None, &run(m.title.trim(), false, false, false, None)));
    }
    if let Some(sub) = m.subtitle.as_deref().filter(|s| !s.trim().is_empty()) {
        body.push_str(&paragraph(Some("Subtitle"), None, &run(sub.trim(), false, false, false, None)));
    }
    for (ch, num) in book.chapters.iter().zip(section_numbers(&book.chapters)) {
        body.push_str(&paragraph(
            Some("Heading1"),
            None,
            &run(&heading_text(ch, num, &lang), false, false, false, None),
        ));
        if let Some(sub) = ch.subtitle.as_deref().filter(|s| !s.trim().is_empty()) {
            body.push_str(&paragraph(Some("Subtitle"), None, &run(sub.trim(), false, false, false, None)));
        }
        for block in &ch.blocks {
            match block {
                Block::Paragraph { inlines, align } => {
                    let jc = match align {
                        Align::Center => Some("center"),
                        Align::Right => Some("right"),
                        Align::Left => Some("left"),
                        Align::Justify => None,
                    };
                    body.push_str(&paragraph(None, jc, &runs(inlines, parts, false)));
                }
                Block::Heading { level, inlines } => {
                    let style = format!("Heading{}", (*level).clamp(2, 6));
                    body.push_str(&paragraph(Some(&style), None, &runs(inlines, parts, false)));
                }
                Block::Quote { inlines } => {
                    body.push_str(&paragraph(Some("Quote"), None, &runs(inlines, parts, false)))
                }
                Block::Image(p) => body.push_str(&picture(p, parts, text_area)?),
                Block::SceneBreak => {
                    body.push_str(&paragraph(None, Some("center"), &run("* * *", false, false, false, None)))
                }
            }
        }
    }
    Ok(format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <w:document xmlns:w=\"{W}\" xmlns:r=\"{R}\" xmlns:wp=\"{WP}\"><w:body>\n{body}\
         <w:sectPr><w:footnotePr><w:numRestart w:val=\"continuous\"/></w:footnotePr>\
         <w:pgSz w:w=\"{w}\" w:h=\"{h}\"/>\
         <w:pgMar w:top=\"1418\" w:right=\"1418\" w:bottom=\"1418\" w:left=\"1418\" w:header=\"709\" w:footer=\"709\" w:gutter=\"0\"/>\
         </w:sectPr></w:body></w:document>"
    ))
}

fn styles_xml(lang_tag: &str) -> String {
    let heading = |level: u8, size: u32, extra: &str| {
        format!(
            "<w:style w:type=\"paragraph\" w:styleId=\"Heading{level}\"><w:name w:val=\"heading {level}\"/>\
             <w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:qFormat/>\
             <w:pPr><w:keepNext/>{extra}<w:spacing w:before=\"480\" w:after=\"240\"/><w:ind w:firstLine=\"0\"/>\
             <w:outlineLvl w:val=\"{}\"/></w:pPr><w:rPr><w:b/><w:sz w:val=\"{size}\"/></w:rPr></w:style>",
            level - 1
        )
    };
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
<w:styles xmlns:w=\"{W}\">\
<w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii=\"Georgia\" w:hAnsi=\"Georgia\" w:cs=\"Georgia\"/>\
<w:sz w:val=\"24\"/><w:lang w:val=\"{lang_tag}\"/></w:rPr></w:rPrDefault>\
<w:pPrDefault><w:pPr><w:spacing w:after=\"0\" w:line=\"360\" w:lineRule=\"auto\"/></w:pPr></w:pPrDefault></w:docDefaults>\
<w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/><w:qFormat/>\
<w:pPr><w:ind w:firstLine=\"425\"/></w:pPr></w:style>\
<w:style w:type=\"paragraph\" w:styleId=\"Title\"><w:name w:val=\"Title\"/><w:basedOn w:val=\"Normal\"/><w:qFormat/>\
<w:pPr><w:jc w:val=\"center\"/><w:spacing w:before=\"2400\" w:after=\"240\"/><w:ind w:firstLine=\"0\"/></w:pPr>\
<w:rPr><w:sz w:val=\"48\"/></w:rPr></w:style>\
<w:style w:type=\"paragraph\" w:styleId=\"Subtitle\"><w:name w:val=\"Subtitle\"/><w:basedOn w:val=\"Normal\"/><w:qFormat/>\
<w:pPr><w:jc w:val=\"center\"/><w:spacing w:after=\"360\"/><w:ind w:firstLine=\"0\"/></w:pPr><w:rPr><w:i/></w:rPr></w:style>\
{}{}{}{}{}\
<w:style w:type=\"paragraph\" w:styleId=\"Quote\"><w:name w:val=\"Quote\"/><w:basedOn w:val=\"Normal\"/><w:qFormat/>\
<w:pPr><w:spacing w:before=\"120\" w:after=\"120\"/><w:ind w:left=\"720\" w:right=\"720\" w:firstLine=\"0\"/></w:pPr>\
<w:rPr><w:sz w:val=\"22\"/></w:rPr></w:style>\
<w:style w:type=\"paragraph\" w:customStyle=\"1\" w:styleId=\"Picture\"><w:name w:val=\"Picture\"/><w:basedOn w:val=\"Normal\"/>\
<w:pPr><w:spacing w:before=\"240\" w:after=\"120\" w:line=\"240\" w:lineRule=\"auto\"/><w:ind w:firstLine=\"0\"/><w:jc w:val=\"center\"/></w:pPr></w:style>\
<w:style w:type=\"paragraph\" w:styleId=\"Caption\"><w:name w:val=\"caption\"/><w:basedOn w:val=\"Normal\"/><w:qFormat/>\
<w:pPr><w:spacing w:after=\"240\"/><w:ind w:firstLine=\"0\"/><w:jc w:val=\"center\"/></w:pPr><w:rPr><w:i/><w:sz w:val=\"20\"/></w:rPr></w:style>\
<w:style w:type=\"paragraph\" w:styleId=\"FootnoteText\"><w:name w:val=\"footnote text\"/><w:basedOn w:val=\"Normal\"/>\
<w:pPr><w:spacing w:line=\"240\" w:lineRule=\"auto\"/><w:ind w:firstLine=\"0\"/></w:pPr><w:rPr><w:sz w:val=\"20\"/></w:rPr></w:style>\
<w:style w:type=\"character\" w:styleId=\"FootnoteReference\"><w:name w:val=\"footnote reference\"/>\
<w:rPr><w:vertAlign w:val=\"superscript\"/></w:rPr></w:style>\
<w:style w:type=\"character\" w:styleId=\"Hyperlink\"><w:name w:val=\"Hyperlink\"/>\
<w:rPr><w:color w:val=\"1F4E79\"/><w:u w:val=\"single\"/></w:rPr></w:style>\
</w:styles>",
        heading(1, 32, "<w:pageBreakBefore/><w:jc w:val=\"center\"/>"),
        heading(2, 26, ""),
        heading(3, 24, ""),
        heading(4, 24, ""),
        heading(5, 24, ""),
    )
}

fn footnotes_xml(notes: &[String]) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <w:footnotes xmlns:w=\"{W}\" xmlns:r=\"{R}\">\
         <w:footnote w:type=\"separator\" w:id=\"-1\"><w:p><w:r><w:separator/></w:r></w:p></w:footnote>\
         <w:footnote w:type=\"continuationSeparator\" w:id=\"0\"><w:p><w:r><w:continuationSeparator/></w:r></w:p></w:footnote>\
         {}</w:footnotes>",
        notes.concat()
    )
}

/// Le livre en document Word.
pub fn export_docx(book: &Book) -> Result<Vec<u8>, Error> {
    let mut parts = Parts { book, links: BTreeMap::new(), notes: Vec::new(), images: Vec::new(), placed: 0 };
    let document = document_xml(book, &mut parts)?;
    let lang_tag = language_tag(&book.metadata.language);
    let has_notes = !parts.notes.is_empty();

    let mut rels = String::from(
        "<Relationship Id=\"rIdStyles\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles\" Target=\"styles.xml\"/>\
         <Relationship Id=\"rIdSettings\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/settings\" Target=\"settings.xml\"/>",
    );
    if has_notes {
        rels.push_str("<Relationship Id=\"rIdFootnotes\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/footnotes\" Target=\"footnotes.xml\"/>");
    }
    for (url, id) in &parts.links {
        rels.push_str(&format!(
            "<Relationship Id=\"{id}\" Type=\"{HYPERLINK_REL}\" Target=\"{}\" TargetMode=\"External\"/>",
            esc(url)
        ));
    }
    for (i, image) in parts.images.iter().enumerate() {
        rels.push_str(&format!(
            "<Relationship Id=\"rIdImage{}\" Type=\"{IMAGE_REL}\" Target=\"media/{}\"/>",
            i + 1,
            image.file_name(i)
        ));
    }
    let footnote_override = if has_notes {
        "<Override PartName=\"/word/footnotes.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.footnotes+xml\"/>"
    } else {
        ""
    };
    let footnote_pr =
        if has_notes { "<w:footnotePr><w:footnote w:id=\"-1\"/><w:footnote w:id=\"0\"/></w:footnotePr>" } else { "" };
    let m = &book.metadata;

    let files: Vec<(&str, String)> = vec![
        (
            "[Content_Types].xml",
            format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
                 <Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
                 <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
                 <Default Extension=\"xml\" ContentType=\"application/xml\"/>\
                 <Default Extension=\"jpg\" ContentType=\"image/jpeg\"/>\
                 <Default Extension=\"png\" ContentType=\"image/png\"/>\
                 <Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/>\
                 <Override PartName=\"/word/styles.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml\"/>\
                 <Override PartName=\"/word/settings.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml\"/>\
                 {footnote_override}\
                 <Override PartName=\"/docProps/core.xml\" ContentType=\"application/vnd.openxmlformats-package.core-properties+xml\"/>\
                 </Types>"
            ),
        ),
        (
            "_rels/.rels",
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
             <Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">\
             <Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/>\
             <Relationship Id=\"rId2\" Type=\"http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties\" Target=\"docProps/core.xml\"/>\
             </Relationships>"
                .to_string(),
        ),
        (
            "docProps/core.xml",
            format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
                 <cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" \
                 xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:dcterms=\"http://purl.org/dc/terms/\" \
                 xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\">\
                 <dc:title>{}</dc:title><dc:creator>{}</dc:creator><dc:language>{}</dc:language>\
                 <cp:lastModifiedBy>Manuce</cp:lastModifiedBy></cp:coreProperties>",
                esc(m.title.trim()),
                esc(m.author.trim()),
                esc(&lang_tag)
            ),
        ),
        (
            "word/_rels/document.xml.rels",
            format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
                 <Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">{rels}</Relationships>"
            ),
        ),
        ("word/document.xml", document),
        ("word/styles.xml", styles_xml(&lang_tag)),
        (
            "word/settings.xml",
            format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
                 <w:settings xmlns:w=\"{W}\"><w:defaultTabStop w:val=\"708\"/>{footnote_pr}\
                 <w:compat><w:compatSetting w:name=\"compatibilityMode\" w:uri=\"http://schemas.microsoft.com/office/word\" w:val=\"15\"/></w:compat>\
                 </w:settings>"
            ),
        ),
    ];

    let mut buf = Cursor::new(Vec::new());
    let mut zip = zip::ZipWriter::new(&mut buf);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (name, content) in &files {
        zip.start_file(*name, options)?;
        zip.write_all(content.as_bytes())?;
    }
    if has_notes {
        zip.start_file("word/footnotes.xml", options)?;
        zip.write_all(footnotes_xml(&parts.notes).as_bytes())?;
    }
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    for (i, image) in parts.images.iter().enumerate() {
        zip.start_file(format!("word/media/{}", image.file_name(i)), stored)?;
        zip.write_all(&image.data)?;
    }
    zip.finish()?;
    Ok(buf.into_inner())
}

/// Fait du fichier (Word ou LibreOffice) que l'on vient d'exporter le manuscrit de référence du
/// livre : quand le correcteur le renvoie, « Réimporter » applique ses
/// corrections section par section, en gardant la mise en page, les réglages et
/// les types de sections faits dans Manuce.
///
/// Chaque section reçoit l'origine qu'aurait une section importée de ce fichier
/// (titre tel que Manuce le relira, début du texte, empreinte du texte actuel),
/// sans relire le fichier : les sections vides, que l'import ignore, restent
/// ainsi rattachées.
pub fn adopt_as_manuscript(book: &mut Book, path: &Path) -> Result<(), Error> {
    if !path.is_file() {
        return Err(Error::Io(std::io::Error::from(std::io::ErrorKind::NotFound)));
    }
    let lang = primary_language(&book.metadata.language);
    // Les images ajoutées dans Manuce viennent désormais du manuscrit, comme les autres.
    for picture in book.pictures_mut().filter(|p| p.digest.is_none()) {
        picture.digest = read_image(&picture.path).ok().map(|(data, _)| fnv1a32(&data));
    }
    let numbers = section_numbers(&book.chapters);
    for (ch, num) in book.chapters.iter_mut().zip(numbers) {
        let title = classify_title(&heading_text(ch, num, &lang)).title;
        ch.origin = Some(Origin {
            signature: Signature { title, start: start_of(&ch.blocks) },
            fingerprint: Some(fingerprint(&ch.blocks)),
            split: false,
            absorbed: Vec::new(),
        });
    }
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    book.source = Some(Source { path: absolute.to_string_lossy().into_owned(), modified_ms: file_modified_ms(path) });
    Ok(())
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::import::docx::import_docx;
    use crate::import::markdown::import_markdown;
    use crate::model::Chapter;

    /// Ce qui doit survivre à l'aller-retour Manuce → Word → Manuce.
    fn shape(ch: &Chapter) -> (ChapterKind, Option<String>, Option<String>, bool, String) {
        (ch.kind, ch.title.clone(), ch.subtitle.clone(), ch.numbered, serde_json::to_string(&ch.blocks).unwrap())
    }

    /// Un livre qui contient tout ce que les exports pour correcteur doivent garder.
    fn full_book() -> Book {
        let md = "---\ntitre: La Maison\nauteur: Camille Martin\nlangue: fr\n---\n\n\
                  # Dédicace\n\nÀ Jeanne.\n\n\
                  # Prologue\n\nIl était *une* fois, **vraiment**[^1].\n\n* * *\n\nSuite avec un [lien](https://exemple.fr).\n\n\
                  # Première partie\n\n# Chapitre 1 : Départ\n\n## Un intertitre\n\nTexte\tavec tabulation.\n\n> Une citation.\n\n\
                  # Deuxième partie : L'hiver\n\n# Chapitre 2\n\nSans titre, numéroté.\n\n\
                  # Remerciements\n\nMerci.\n\n\
                  [^1]: Une note avec *italique*.\n";
        let mut book = import_markdown(md).unwrap();
        // Ce que l'éditeur de Manuce sait faire et que le Markdown n'exprime pas.
        book.chapters[1].subtitle = Some("Il y a longtemps".into());
        book.chapters[1].blocks.push(Block::Paragraph {
            inlines: vec![Inline::styled("Au centre", false, false, true), Inline::Break, Inline::text("ligne 2")],
            align: Align::Center,
        });
        book.chapters[1]
            .blocks
            .push(Block::Paragraph { inlines: vec![Inline::text("À droite")], align: Align::Right });
        book.chapters[3].blocks.push(Block::Heading { level: 3, inlines: vec![Inline::text("Plus bas")] });
        book
    }

    #[test]
    fn round_trip() {
        check_round_trip(export_docx, import_docx);
    }

    /// Exporté puis réimporté, le livre est le même ; le fichier est bien formé.
    pub(in crate::export) fn check_round_trip(
        export: fn(&Book) -> Result<Vec<u8>, Error>,
        import: fn(&[u8]) -> Result<Book, Error>,
    ) {
        let mut book = full_book();
        let bytes = export(&book).unwrap();
        let back = import(&bytes).unwrap();
        assert_eq!(back.metadata.title, "La Maison");
        assert_eq!(back.metadata.author, "Camille Martin");
        assert_eq!(back.chapters.len(), book.chapters.len());
        for (a, b) in book.chapters.iter().zip(&back.chapters) {
            assert_eq!(shape(a), shape(b), "section {:?}", a.title);
        }
        // Une section spéciale sans titre reçoit son nom usuel, et garde son type.
        let mut foreword = book.chapters[0].clone();
        foreword.kind = ChapterKind::Foreword;
        book.chapters.insert(1, foreword);
        let again = import(&export(&book).unwrap()).unwrap();
        assert_eq!(again.chapters[1].kind, ChapterKind::Foreword);
        assert_eq!(again.chapters[1].title.as_deref(), Some("Avant-propos"));

        // Chaque partie XML est bien formée.
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        for i in 0..zip.len() {
            let mut f = zip.by_index(i).unwrap();
            let mut s = String::new();
            std::io::Read::read_to_string(&mut f, &mut s).unwrap();
            if f.name().unwrap() == "mimetype" {
                continue;
            }
            roxmltree::Document::parse(&s).unwrap_or_else(|e| panic!("{}: {e}", f.name().unwrap()));
        }
    }

    /// Le correcteur modifie le fichier exporté ; Manuce applique ses corrections.
    #[test]
    fn corrections_come_back() {
        let md = "---\ntitre: Essai\nlangue: fr\n---\n\n# Avant-propos\n\nPourquoi ce livre.\n\n\
                  # Chapitre 1\n\nUn texte avec une faute d'ortografe.\n\n# Un titre libre\n\nTexte libre.\n\n\
                  # Remerciements\n\nMerci.\n";
        let mut book = import_markdown(md).unwrap();
        // Réglages faits dans Manuce, que le réimport doit garder.
        book.chapters[2].numbered = false;
        book.chapters[2].subtitle = Some("Sous-titre Manuce".into());
        book.settings.font_size_pt = 12.5;
        book.chapters[0].title = None; // l'avant-propos prend son nom usuel

        let dir = std::env::temp_dir().join(format!("manuce-docx-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("essai.docx");
        std::fs::write(&path, export_docx(&book).unwrap()).unwrap();
        adopt_as_manuscript(&mut book, &path).unwrap();
        assert!(book.source.as_ref().unwrap().path.ends_with("essai.docx"));

        // Rien n'a changé : rien à réimporter.
        let (same, report) = crate::reimport::reimport_file(&book, &path).unwrap();
        assert!(report.updated.is_empty() && report.added.is_empty() && report.removed.is_empty(), "{report:?}");
        assert_eq!(same.chapters, book.chapters);

        // Le correcteur corrige la faute, en modifications suivies, et laisse un commentaire.
        let bytes = std::fs::read(&path).unwrap();
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for i in 0..zip.len() {
            let mut f = zip.by_index(i).unwrap();
            let mut s = String::new();
            std::io::Read::read_to_string(&mut f, &mut s).unwrap();
            let s = s.replace(
                "ortografe",
                "</w:t></w:r><w:del w:id=\"91\" w:author=\"Correcteur\"><w:r><w:delText>ortografe</w:delText></w:r></w:del>\
                 <w:ins w:id=\"92\" w:author=\"Correcteur\"><w:r><w:t>orthographe</w:t></w:r></w:ins>\
                 <w:commentRangeStart w:id=\"93\"/><w:r><w:t xml:space=\"preserve\">",
            );
            out.start_file(f.name().unwrap().to_string(), SimpleFileOptions::default()).unwrap();
            out.write_all(s.as_bytes()).unwrap();
        }
        std::fs::write(&path, out.finish().unwrap().into_inner()).unwrap();

        let (fixed, report) = crate::reimport::reimport_file(&book, &path).unwrap();
        assert_eq!(report.updated.len(), 1, "{report:?}");
        assert!(report.manuce_edits_lost.is_empty() && report.removed.is_empty() && report.added.is_empty());
        assert_eq!(
            crate::model::plain_text(fixed.chapters[1].blocks[0].inlines().unwrap()),
            "Un texte avec une faute d'orthographe."
        );
        assert_eq!(fixed.chapters[0].title, None);
        assert_eq!(fixed.chapters[0].kind, ChapterKind::Foreword);
        assert!(!fixed.chapters[2].numbered);
        assert_eq!(fixed.chapters[2].subtitle.as_deref(), Some("Sous-titre Manuce"));
        assert_eq!(fixed.settings.font_size_pt, 12.5);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn store_links_point_to_their_default_address() {
        let mut book = import_markdown("# Un\n\nLe tome 2.\n").unwrap();
        book.store_links.push(crate::model::StoreLink {
            id: "t2".into(),
            name: "Tome 2".into(),
            default_url: "https://auteur.fr/t2".into(),
            ..Default::default()
        });
        if let Some(Inline::Text { link, .. }) = book.chapters[0].blocks[0].inlines_mut().unwrap().first_mut() {
            *link = Some(Link::Store { store: "t2".into() });
        }
        let back = import_docx(&export_docx(&book).unwrap()).unwrap();
        assert!(matches!(
            back.chapters[0].blocks[0].inlines().unwrap().first(),
            Some(Inline::Text { link: Some(Link::Url(u)), .. }) if u == "https://auteur.fr/t2"
        ));
    }
}
