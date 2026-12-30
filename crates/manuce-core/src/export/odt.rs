//! Export LibreOffice (.odt, format OpenDocument), pour envoyer le texte à un
//! correcteur : le pendant de l'export Word (voir [`super::docx`]), avec le
//! même contenu, et fait lui aussi pour revenir (voir le test `round_trip`).

use std::io::{Cursor, Write};

use zip::CompressionMethod;
use zip::write::SimpleFileOptions;

use super::docx::{EmbeddedImage, MARGIN, embed, heading_text, language_tag, link_url, page_size};
use super::epub::esc;
use crate::Error;
use crate::model::{Align, Block, Book, Inline, Picture, primary_language, section_numbers};

const MIMETYPE: &str = "application/vnd.oasis.opendocument.text";

const NAMESPACES: &str = "xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" \
     xmlns:style=\"urn:oasis:names:tc:opendocument:xmlns:style:1.0\" \
     xmlns:text=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\" \
     xmlns:draw=\"urn:oasis:names:tc:opendocument:xmlns:drawing:1.0\" \
     xmlns:fo=\"urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0\" \
     xmlns:svg=\"urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0\" \
     xmlns:meta=\"urn:oasis:names:tc:opendocument:xmlns:meta:1.0\" \
     xmlns:xlink=\"http://www.w3.org/1999/xlink\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" \
     office:version=\"1.3\"";

struct Parts<'a> {
    book: &'a Book,
    text_area: (u32, u32),
    notes: usize,
    images: Vec<EmbeddedImage>,
    placed: usize,
}

/// Le texte, échappé. OpenDocument réduit les espaces qui se suivent, et
/// celles du début de paragraphe : elles ont leur propre élément.
fn text(s: &str) -> String {
    let mut out = String::new();
    let mut plain = String::new();
    let mut after_space = true;
    for c in s.chars() {
        let element = match c {
            '\t' => "<text:tab/>",
            ' ' if after_space => "<text:s/>",
            _ => {
                plain.push(c);
                after_space = c == ' ';
                continue;
            }
        };
        out.push_str(&esc(&std::mem::take(&mut plain)));
        out.push_str(element);
        after_space = true;
    }
    out.push_str(&esc(&plain));
    out
}

/// Nom du style de caractères d'une mise en forme (« Tbi » : gras italique).
fn format_style(italic: bool, bold: bool, small_caps: bool) -> String {
    let mut name = String::from("T");
    for (set, letter) in [(bold, 'b'), (italic, 'i'), (small_caps, 's')] {
        if set {
            name.push(letter);
        }
    }
    name
}

fn runs(inlines: &[Inline], parts: &mut Parts, in_note: bool) -> String {
    let mut out = String::new();
    for inline in inlines {
        match inline {
            Inline::Break => out.push_str("<text:line-break/>"),
            Inline::Text { text: content, italic, bold, small_caps, link, .. } => {
                let mut run = text(content);
                if *italic || *bold || *small_caps {
                    let style = format_style(*italic, *bold, *small_caps);
                    run = format!("<text:span text:style-name=\"{style}\">{run}</text:span>");
                }
                if let Some(url) = link.as_ref().and_then(|l| link_url(parts.book, l)) {
                    run = format!("<text:a xlink:type=\"simple\" xlink:href=\"{}\">{run}</text:a>", esc(&url));
                }
                out.push_str(&run);
            }
            Inline::Note { inlines } if !in_note => {
                parts.notes += 1;
                let n = parts.notes;
                let body = runs(inlines, parts, true);
                out.push_str(&format!(
                    "<text:note text:id=\"ftn{n}\" text:note-class=\"footnote\"><text:note-citation>{n}</text:note-citation>\
                     <text:note-body><text:p text:style-name=\"Footnote\">{body}</text:p></text:note-body></text:note>"
                ));
            }
            Inline::Note { .. } => {}
        }
    }
    out
}

fn paragraph(style: &str, body: &str) -> String {
    format!("<text:p text:style-name=\"{style}\">{body}</text:p>\n")
}

fn heading(level: u8, body: &str) -> String {
    format!("<text:h text:style-name=\"Heading_20_{level}\" text:outline-level=\"{level}\">{body}</text:h>\n")
}

/// Une image centrée, à la largeur choisie dans Manuce, suivie de sa légende.
fn picture(p: &Picture, parts: &mut Parts) -> Result<String, Error> {
    let index = embed(&mut parts.images, &p.path)?;
    parts.placed += 1;
    let image = &parts.images[index];
    let (cx, cy) = image.size(p.width, parts.text_area);
    let cm = |emu: u64| emu as f64 / 360_000.0;
    let alt = p.alt.as_deref().map(str::trim).filter(|alt| !alt.is_empty());
    let mut out = paragraph(
        "Picture",
        &format!(
            "<draw:frame draw:name=\"Image {}\" text:anchor-type=\"as-char\" svg:width=\"{:.4}cm\" svg:height=\"{:.4}cm\">\
             <draw:image xlink:href=\"Pictures/{}\" xlink:type=\"simple\" xlink:show=\"embed\" xlink:actuate=\"onLoad\"/>{}\
             </draw:frame>",
            parts.placed,
            cm(cx),
            cm(cy),
            image.file_name(index),
            alt.map(|alt| format!("<svg:desc>{}</svg:desc>", esc(alt))).unwrap_or_default()
        ),
    );
    if let Some(caption) = p.caption.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
        out.push_str(&paragraph("Caption", &text(caption)));
    }
    Ok(out)
}

fn content_xml(book: &Book, parts: &mut Parts) -> Result<String, Error> {
    let m = &book.metadata;
    let lang = primary_language(&m.language);
    let filled = |s: &Option<String>| s.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    let mut body = String::new();
    if !m.title.trim().is_empty() {
        body.push_str(&paragraph("Title", &text(m.title.trim())));
    }
    if let Some(subtitle) = filled(&m.subtitle) {
        body.push_str(&paragraph("Subtitle", &text(&subtitle)));
    }
    for (ch, number) in book.chapters.iter().zip(section_numbers(&book.chapters)) {
        body.push_str(&heading(1, &text(&heading_text(ch, number, &lang))));
        if let Some(subtitle) = filled(&ch.subtitle) {
            body.push_str(&paragraph("Subtitle", &text(&subtitle)));
        }
        for block in &ch.blocks {
            let xml = match block {
                Block::Paragraph { inlines, align } => {
                    let style = match align {
                        Align::Center => "Pcenter",
                        Align::Right => "Pright",
                        Align::Left => "Pleft",
                        Align::Justify => "Text_20_body",
                    };
                    paragraph(style, &runs(inlines, parts, false))
                }
                Block::Heading { level, inlines } => heading((*level).clamp(2, 6), &runs(inlines, parts, false)),
                Block::Quote { inlines } => paragraph("Quotations", &runs(inlines, parts, false)),
                Block::Image(p) => picture(p, parts)?,
                Block::SceneBreak => paragraph("Pcenter", "* * *"),
            };
            body.push_str(&xml);
        }
    }

    let mut automatic = String::new();
    for (name, align) in [("Pcenter", "center"), ("Pright", "end"), ("Pleft", "start")] {
        automatic.push_str(&format!(
            "<style:style style:name=\"{name}\" style:family=\"paragraph\" style:parent-style-name=\"Text_20_body\">\
             <style:paragraph-properties fo:text-align=\"{align}\" fo:text-indent=\"0cm\"/></style:style>"
        ));
    }
    for i in 1..8 {
        let (bold, italic, small_caps) = (i & 1 != 0, i & 2 != 0, i & 4 != 0);
        automatic.push_str(&format!(
            "<style:style style:name=\"{}\" style:family=\"text\"><style:text-properties{}{}{}/></style:style>",
            format_style(italic, bold, small_caps),
            if bold { " fo:font-weight=\"bold\"" } else { "" },
            if italic { " fo:font-style=\"italic\"" } else { "" },
            if small_caps { " fo:font-variant=\"small-caps\"" } else { "" },
        ));
    }
    Ok(format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<office:document-content {NAMESPACES}>\
         <office:automatic-styles>{automatic}</office:automatic-styles>\
         <office:body><office:text>\n{body}</office:text></office:body></office:document-content>"
    ))
}

fn styles_xml(book: &Book) -> String {
    let ((w, h), _) = page_size(book);
    let cm = |twips: u32| format!("{:.4}cm", f64::from(twips) * 2.54 / 1440.0);
    let tag = language_tag(&book.metadata.language);
    let (language, country) = tag.split_once('-').unwrap_or((&tag, "none"));
    let style = |name: &str, parent: &str, attributes: &str, paragraph: &str, text: &str| {
        let display = name.replace("_20_", " ");
        let parent = if parent.is_empty() { String::new() } else { format!(" style:parent-style-name=\"{parent}\"") };
        format!(
            "<style:style style:name=\"{name}\" style:display-name=\"{display}\" style:family=\"paragraph\"{parent}{attributes}>\
             <style:paragraph-properties {paragraph}/><style:text-properties {text}/></style:style>"
        )
    };
    let mut styles = String::new();
    styles.push_str(&style("Standard", "", "", "", ""));
    styles.push_str(&style("Text_20_body", "Standard", "", "fo:text-indent=\"0.75cm\"", ""));
    styles.push_str(&style(
        "Title",
        "Standard",
        "",
        "fo:text-align=\"center\" fo:margin-top=\"4cm\" fo:margin-bottom=\"0.4cm\"",
        "fo:font-size=\"24pt\"",
    ));
    styles.push_str(&style(
        "Subtitle",
        "Standard",
        "",
        "fo:text-align=\"center\" fo:margin-bottom=\"0.6cm\"",
        "fo:font-style=\"italic\"",
    ));
    for (level, size) in [(1, 16), (2, 13), (3, 12), (4, 12), (5, 12), (6, 12)] {
        styles.push_str(&style(
            &format!("Heading_20_{level}"),
            "Standard",
            &format!(" style:next-style-name=\"Text_20_body\" style:default-outline-level=\"{level}\""),
            &format!(
                "fo:margin-top=\"0.85cm\" fo:margin-bottom=\"0.42cm\" fo:keep-with-next=\"always\"{}",
                if level == 1 { " fo:break-before=\"page\" fo:text-align=\"center\"" } else { "" }
            ),
            &format!("fo:font-weight=\"bold\" fo:font-size=\"{size}pt\""),
        ));
    }
    styles.push_str(&style(
        "Quotations",
        "Standard",
        "",
        "fo:margin-left=\"1.25cm\" fo:margin-right=\"1.25cm\" fo:margin-top=\"0.2cm\" fo:margin-bottom=\"0.2cm\"",
        "fo:font-size=\"11pt\"",
    ));
    styles.push_str(&style(
        "Picture",
        "Standard",
        "",
        "fo:text-align=\"center\" fo:line-height=\"100%\" fo:margin-top=\"0.42cm\" fo:margin-bottom=\"0.2cm\"",
        "",
    ));
    styles.push_str(&style(
        "Caption",
        "Standard",
        "",
        "fo:text-align=\"center\" fo:margin-bottom=\"0.42cm\"",
        "fo:font-style=\"italic\" fo:font-size=\"10pt\"",
    ));
    styles.push_str(&style("Footnote", "Standard", "", "fo:line-height=\"100%\"", "fo:font-size=\"10pt\""));
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<office:document-styles {NAMESPACES}>\
         <office:font-face-decls><style:font-face style:name=\"Georgia\" svg:font-family=\"Georgia\" \
         style:font-family-generic=\"roman\"/></office:font-face-decls>\
         <office:styles><style:default-style style:family=\"paragraph\">\
         <style:paragraph-properties fo:line-height=\"150%\"/>\
         <style:text-properties style:font-name=\"Georgia\" fo:font-size=\"12pt\" fo:language=\"{language}\" fo:country=\"{country}\"/>\
         </style:default-style>{styles}\
         <text:notes-configuration text:note-class=\"footnote\" style:num-format=\"1\" style:num-suffix=\" \" text:start-value=\"0\" \
         text:footnotes-position=\"page\" text:start-numbering-at=\"document\"/></office:styles>\
         <office:automatic-styles><style:page-layout style:name=\"Page\"><style:page-layout-properties \
         fo:page-width=\"{}\" fo:page-height=\"{}\" fo:margin=\"{margin}\" fo:margin-top=\"{margin}\" \
         fo:margin-bottom=\"{margin}\" fo:margin-left=\"{margin}\" fo:margin-right=\"{margin}\"/>\
         </style:page-layout></office:automatic-styles>\
         <office:master-styles><style:master-page style:name=\"Standard\" style:page-layout-name=\"Page\"/>\
         </office:master-styles></office:document-styles>",
        cm(w),
        cm(h),
        margin = cm(MARGIN)
    )
}

/// Le livre en document LibreOffice.
pub fn export_odt(book: &Book) -> Result<Vec<u8>, Error> {
    let mut parts = Parts { book, text_area: page_size(book).1, notes: 0, images: Vec::new(), placed: 0 };
    let content = content_xml(book, &mut parts)?;
    let m = &book.metadata;
    let author = match m.author.trim() {
        "" => String::new(),
        author => format!("<meta:initial-creator>{0}</meta:initial-creator><dc:creator>{0}</dc:creator>", esc(author)),
    };
    let meta = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<office:document-meta {NAMESPACES}><office:meta>\
         <meta:generator>Manuce</meta:generator><dc:title>{}</dc:title>{author}<dc:language>{}</dc:language>\
         </office:meta></office:document-meta>",
        esc(m.title.trim()),
        esc(&language_tag(&m.language))
    );
    let entry = |path: &str, media: &str| {
        format!("<manifest:file-entry manifest:full-path=\"{path}\" manifest:media-type=\"{media}\"/>")
    };
    let mut entries = format!(
        "<manifest:file-entry manifest:full-path=\"/\" manifest:version=\"1.3\" manifest:media-type=\"{MIMETYPE}\"/>"
    );
    for name in ["content.xml", "styles.xml", "meta.xml"] {
        entries.push_str(&entry(name, "text/xml"));
    }
    for (i, image) in parts.images.iter().enumerate() {
        entries.push_str(&entry(&format!("Pictures/{}", image.file_name(i)), image.info.format.media_type()));
    }
    let manifest = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<manifest:manifest \
         xmlns:manifest=\"urn:oasis:names:tc:opendocument:xmlns:manifest:1.0\" manifest:version=\"1.3\">{entries}</manifest:manifest>"
    );

    let mut buf = Cursor::new(Vec::new());
    let mut zip = zip::ZipWriter::new(&mut buf);
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    // Le type en premier, sans compression : c'est lui qui identifie le format.
    zip.start_file("mimetype", stored)?;
    zip.write_all(MIMETYPE.as_bytes())?;
    for (name, xml) in [
        ("content.xml", content),
        ("styles.xml", styles_xml(book)),
        ("meta.xml", meta),
        ("META-INF/manifest.xml", manifest),
    ] {
        zip.start_file(name, deflated)?;
        zip.write_all(xml.as_bytes())?;
    }
    for (i, image) in parts.images.iter().enumerate() {
        zip.start_file(format!("Pictures/{}", image.file_name(i)), stored)?;
        zip.write_all(&image.data)?;
    }
    zip.finish()?;
    Ok(buf.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::odt::import_odt;

    #[test]
    fn round_trip() {
        crate::export::docx::tests::check_round_trip(export_odt, import_odt);
    }

    #[test]
    fn spaces_survive() {
        assert_eq!(text(" a  b\tc & d "), "<text:s/>a <text:s/>b<text:tab/>c &amp; d ");
        assert_eq!(text("fin  "), "fin <text:s/>");
    }
}
