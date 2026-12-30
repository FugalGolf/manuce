//! Import des manuscrits LibreOffice (.odt, format OpenDocument).
//!
//! Même principe que l'import Word (voir [`super::docx`]) : on lit le XML du
//! document et on garde ce qui compte pour un livre. Les noms des styles sont
//! en anglais dans le fichier, quelle que soit la langue de LibreOffice (mais
//! Word, qui sait aussi écrire ce format, les traduit). Le texte supprimé en suivi des modifications est rangé à part
//! (`text:tracked-changes`) : il est ignoré, comme les commentaires.
//! Les images restent dans le document (`#Pictures/….png`).

use std::collections::{HashMap, HashSet};
use std::io::{Cursor, Read};

use roxmltree::{Document, Node};

use super::docx::{
    RunCollector, RunFormat, is_generic_author, note_text, parse_xml, read_entry, simplify_language, web_link,
};
use super::structure::{RawKind, RawPara, build_book};
use crate::Error;
use crate::model::{Align, Book, Inline, Link, Metadata, Picture};

const OFFICE: &str = "urn:oasis:names:tc:opendocument:xmlns:office:1.0";
const STYLE: &str = "urn:oasis:names:tc:opendocument:xmlns:style:1.0";
const TEXT: &str = "urn:oasis:names:tc:opendocument:xmlns:text:1.0";
const TABLE: &str = "urn:oasis:names:tc:opendocument:xmlns:table:1.0";
const DRAW: &str = "urn:oasis:names:tc:opendocument:xmlns:drawing:1.0";
const SVG: &str = "urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0";
const FO: &str = "urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0";
const XLINK: &str = "http://www.w3.org/1999/xlink";

fn is(node: &Node, ns: &str, name: &str) -> bool {
    node.has_tag_name((ns, name))
}

/// Une longueur (« 12.5cm », « 5in », « 300pt »…) en centimètres.
fn centimetres(length: &str) -> Option<f64> {
    let length = length.trim();
    let split = length.find(|c: char| c.is_ascii_alphabetic())?;
    let value: f64 = length[..split].trim().parse().ok()?;
    let unit = match &length[split..] {
        "cm" => 1.0,
        "mm" => 0.1,
        "in" | "inch" => 2.54,
        "pt" => 2.54 / 72.0,
        "pc" => 2.54 / 6.0,
        "px" => 2.54 / 96.0,
        _ => return None,
    };
    Some(value * unit)
}

/// Décode un nom de style (« Heading_20_1 » → « heading 1 »).
fn style_name(raw: &str) -> String {
    let mut out = String::new();
    let mut rest = raw;
    while let Some(start) = rest.find('_') {
        let (before, tail) = rest.split_at(start);
        out.push_str(before);
        let code = tail[1..].split_once('_').filter(|(hex, _)| !hex.is_empty());
        match code.and_then(|(hex, after)| Some((char::from_u32(u32::from_str_radix(hex, 16).ok()?)?, after))) {
            Some((c, after)) => {
                out.push(c);
                rest = after;
            }
            None => {
                out.push('_');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out.to_lowercase()
}

#[derive(Debug, Clone, Default)]
struct StyleInfo {
    parent: Option<String>,
    outline_level: Option<u8>,
    run: RunFormat,
    align: Option<Align>,
}

/// Les styles de `styles.xml` et ceux, automatiques, de `content.xml`,
/// rangés par famille (`paragraph`, `text`).
#[derive(Debug, Default)]
struct Styles {
    map: HashMap<(String, String), StyleInfo>,
    language: Option<String>,
    /// Largeur du texte dans la page, en centimètres.
    text_width: Option<f64>,
}

impl Styles {
    fn read(&mut self, doc: &Document) {
        let mut layouts = HashMap::new();
        for node in doc.descendants() {
            let properties = |name: &str| node.children().find(|n| is(n, STYLE, name));
            if is(&node, STYLE, "style") {
                let (Some(name), Some(family)) = (node.attribute((STYLE, "name")), node.attribute((STYLE, "family")))
                else {
                    continue;
                };
                let text = properties("text-properties");
                let get = |name: &str| text.and_then(|t| t.attribute((FO, name)));
                let info = StyleInfo {
                    parent: node.attribute((STYLE, "parent-style-name")).map(str::to_string),
                    outline_level: node.attribute((STYLE, "default-outline-level")).and_then(|l| l.parse().ok()),
                    run: RunFormat {
                        italic: get("font-style").map(|v| v == "italic" || v == "oblique"),
                        bold: get("font-weight")
                            .map(|v| v == "bold" || v.parse::<u16>().is_ok_and(|weight| weight >= 600)),
                        small_caps: get("font-variant").map(|v| v == "small-caps"),
                    },
                    align: properties("paragraph-properties").and_then(|p| p.attribute((FO, "text-align"))).map(
                        |align| match align {
                            "center" => Align::Center,
                            "end" | "right" => Align::Right,
                            _ => Align::Justify, // gauche ou justifié : le thème décide
                        },
                    ),
                };
                self.map.insert((family.to_string(), name.to_string()), info);
            } else if is(&node, STYLE, "default-style") && node.attribute((STYLE, "family")) == Some("paragraph") {
                let get = |name: &str| {
                    let value = properties("text-properties")?.attribute((FO, name))?;
                    Some(value).filter(|v| !v.is_empty() && !matches!(*v, "none" | "zxx"))
                };
                self.language = get("language").map(|language| match get("country") {
                    Some(country) => format!("{language}-{country}"),
                    None => language.to_string(),
                });
            } else if is(&node, STYLE, "page-layout") {
                let length = |name: &str| {
                    let p = properties("page-layout-properties")?;
                    centimetres(p.attribute((FO, name)).or_else(|| p.attribute((FO, "margin")))?)
                };
                if let (Some(name), Some(page)) = (node.attribute((STYLE, "name")), length("page-width")) {
                    let margins = length("margin-left").unwrap_or(2.0) + length("margin-right").unwrap_or(2.0);
                    layouts.insert(name.to_string(), (page - margins).max(1.0));
                }
            } else if is(&node, STYLE, "master-page")
                && (self.text_width.is_none() || node.attribute((STYLE, "name")) == Some("Standard"))
            {
                let layout = node.attribute((STYLE, "page-layout-name")).and_then(|name| layouts.get(name));
                self.text_width = layout.copied().or(self.text_width);
            }
        }
    }

    /// Un style et ceux dont il hérite, du plus proche au plus lointain.
    fn chain<'a>(&'a self, family: &str, name: Option<&'a str>) -> Vec<(&'a str, Option<&'a StyleInfo>)> {
        let mut out = Vec::new();
        let mut current = name;
        while let Some(name) = current.filter(|_| out.len() <= 12) {
            let info = self.map.get(&(family.to_string(), name.to_string()));
            out.push((name, info));
            current = info.and_then(|i| i.parent.as_deref());
        }
        out
    }

    fn para_kind(&self, style: Option<&str>, heading: Option<u8>) -> RawKind {
        let chain = self.chain("paragraph", style);
        for (name, info) in &chain {
            let name = style_name(name);
            match name.as_str() {
                "title" | "titre" => return RawKind::Title,
                "subtitle" | "sous-titre" => return RawKind::Subtitle,
                "quotations" | "quote" | "intense quote" | "block text" | "citation" | "citation intense" => {
                    return RawKind::Quote;
                }
                "caption" | "légende" | "illustration" | "figure" | "drawing" => return RawKind::Caption,
                _ => {}
            }
            // Le niveau écrit sur le titre lui-même l'emporte sur celui du style.
            let level = heading
                .or_else(|| name.strip_prefix("heading ").and_then(|n| n.trim().parse().ok()))
                .or_else(|| info.and_then(|i| i.outline_level));
            if let Some(level) = level.filter(|l| (1..=9).contains(l)) {
                return RawKind::Heading(level);
            }
        }
        heading.map_or(RawKind::Normal, |level| RawKind::Heading(level.clamp(1, 9)))
    }

    fn run_format(&self, family: &str, style: Option<&str>) -> RunFormat {
        let chain = self.chain(family, style);
        chain.iter().filter_map(|(_, info)| *info).fold(RunFormat::default(), |acc, info| acc.over(info.run))
    }

    fn align(&self, style: Option<&str>) -> Align {
        self.chain("paragraph", style).iter().find_map(|(_, info)| info.and_then(|i| i.align)).unwrap_or_default()
    }

    /// Le style « Ligne horizontale » de LibreOffice : un changement de scène.
    fn is_rule(&self, style: Option<&str>) -> bool {
        self.chain("paragraph", style).iter().any(|(name, _)| style_name(name) == "horizontal line")
    }
}

struct Ctx {
    styles: Styles,
    /// Empreintes des images rangées dans le document.
    images: HashMap<String, String>,
}

/// Décode les « %20 » d'une adresse de fichier.
fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let code = (bytes[i] == b'%').then(|| s.get(i + 1..i + 3)).flatten();
        match code.and_then(|hex| u8::from_str_radix(hex, 16).ok()) {
            Some(byte) => {
                out.push(byte);
                i += 3;
            }
            None => {
                out.push(bytes[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// L'image désignée par `href` : dans le document, ou un fichier lié.
fn picture_at(href: &str, ctx: &Ctx) -> Option<Picture> {
    let entry = href.strip_prefix("./").unwrap_or(href);
    if let Some(digest) = ctx.images.get(entry) {
        let mut picture = Picture::new(format!("#{entry}"));
        picture.digest = Some(digest.clone());
        return Some(picture);
    }
    // Image liée : adresse complète, ou relative au document vu comme un dossier.
    if let Some(path) = href.strip_prefix("file://") {
        let path = percent_decode(path);
        // Windows : « /C:/… ».
        let windows = path.as_bytes().get(2) == Some(&b':');
        return Some(Picture::new(if windows { path[1..].to_string() } else { path }));
    }
    href.strip_prefix("../").map(|path| Picture::new(percent_decode(path)))
}

/// Un cadre (`draw:frame`) : une image, ou une zone de texte, qui sert surtout
/// à tenir ensemble une image et sa légende.
fn read_frame(frame: Node, ctx: &Ctx, out: &mut Vec<RawPara>) {
    if let Some(text_box) = frame.children().find(|n| is(n, DRAW, "text-box")) {
        let mut content = Vec::new();
        read_blocks(text_box, ctx, &mut content);
        let (images, mut texts): (Vec<_>, Vec<_>) = content.into_iter().partition(|p| p.image.is_some());
        if !images.is_empty() {
            // Dans Manuce, la légende suit l'image.
            texts.iter_mut().for_each(|p| p.kind = RawKind::Caption);
        }
        out.extend(images.into_iter().chain(texts));
        return;
    }
    // La même image peut être fournie en plusieurs formats : on préfère celui que Manuce sait lire.
    let sources: Vec<&str> = frame
        .children()
        .filter(|n| is(n, DRAW, "image"))
        .filter_map(|n| n.attribute((XLINK, "href")))
        .filter(|href| !href.contains("ObjectReplacements/"))
        .collect();
    let readable = |href: &&&str| {
        let lower = href.to_lowercase();
        [".jpg", ".jpeg", ".png"].iter().any(|ext| lower.ends_with(ext))
    };
    let source = sources.iter().find(readable).or(sources.first());
    let Some(mut picture) = source.and_then(|href| picture_at(href, ctx)) else { return };
    let text = |name: &str| {
        let node = frame.children().find(|n| is(n, SVG, name))?;
        node.text().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
    };
    picture.alt = text("desc").or_else(|| text("title"));
    let relative = frame.attribute((STYLE, "rel-width")).and_then(|w| w.strip_suffix('%')?.trim().parse::<f64>().ok());
    let absolute = || {
        let width = centimetres(frame.attribute((SVG, "width"))?)?;
        Some(width / ctx.styles.text_width.unwrap_or(17.0) * 100.0)
    };
    if let Some(width) = relative.or_else(absolute) {
        picture.width = width.round().clamp(10.0, 100.0) as u8;
    }
    out.push(RawPara::image(picture));
}

fn read_runs(node: Node, ctx: &Ctx, format: RunFormat, out: &mut RunCollector) {
    for n in node.children() {
        if n.is_text() {
            out.push_text(n.text().unwrap_or(""), format);
            continue;
        }
        let tag = n.tag_name();
        match (tag.namespace().unwrap_or(""), tag.name()) {
            (TEXT, "span") => {
                let style = ctx.styles.run_format("text", n.attribute((TEXT, "style-name")));
                read_runs(n, ctx, style.over(format), out);
            }
            (TEXT, "a") => {
                let outer = out.link.take();
                out.link = n.attribute((XLINK, "href")).and_then(web_link).map(Link::Url).or_else(|| outer.clone());
                read_runs(n, ctx, format, out);
                out.link = outer;
            }
            (TEXT, "s") => out.push_text(" ", format),
            (TEXT, "tab") => out.push_text("\t", format),
            (TEXT, "line-break") => out.inlines.push(Inline::Break),
            // Note de bas de page ou de fin : elle est écrite à son appel.
            (TEXT, "note") => {
                if let Some(body) = n.children().find(|n| is(n, TEXT, "note-body")) {
                    let mut paras = Vec::new();
                    read_blocks(body, ctx, &mut paras);
                    out.inlines.push(Inline::Note { inlines: note_text(paras) });
                }
            }
            (DRAW, "frame") => {
                let mut blocks = Vec::new();
                read_frame(n, ctx, &mut blocks);
                out.push_blocks(blocks);
            }
            // Contenu à ne pas reprendre : prononciation, texte masqué, scripts.
            (TEXT, "ruby-text" | "hidden-text" | "hidden-paragraph" | "script") => {}
            // Les autres éléments du texte (champs, repères…) valent par ce qu'ils affichent.
            (TEXT, _) | (DRAW, "a" | "g") => read_runs(n, ctx, format, out),
            // office:annotation (commentaires), formes dessinées…
            _ => {}
        }
    }
}

fn read_paragraph(p: Node, ctx: &Ctx, out: &mut Vec<RawPara>) {
    let style = p.attribute((TEXT, "style-name"));
    let heading =
        is(&p, TEXT, "h").then(|| p.attribute((TEXT, "outline-level")).and_then(|l| l.parse().ok()).unwrap_or(1));
    let kind = ctx.styles.para_kind(style, heading);
    // Comme pour Word : l'aspect d'un titre ou d'une citation revient au thème.
    let format = match kind {
        RawKind::Normal => ctx.styles.run_format("paragraph", style),
        _ => RunFormat::default(),
    };
    let mut collector = RunCollector::new();
    read_runs(p, ctx, format, &mut collector);
    collector.finish(kind, ctx.styles.align(style), out);
    if ctx.styles.is_rule(style) {
        out.push(RawPara::scene_break());
    }
}

fn read_blocks(node: Node, ctx: &Ctx, out: &mut Vec<RawPara>) {
    for n in node.children().filter(Node::is_element) {
        let tag = n.tag_name();
        match (tag.namespace().unwrap_or(""), tag.name()) {
            (TEXT, "p" | "h") => read_paragraph(n, ctx, out),
            // Image ancrée à la page plutôt qu'à un paragraphe.
            (DRAW, "frame") => read_frame(n, ctx, out),
            (TEXT, "list" | "list-item" | "list-header" | "section" | "numbered-paragraph")
            | (TABLE, "table" | "table-row" | "table-cell" | "table-rows" | "table-header-rows" | "table-row-group") => {
                read_blocks(n, ctx, out)
            }
            // Suppressions suivies, tables des matières et index : Manuce refait les siens.
            _ => {}
        }
    }
}

fn apply_meta(xml: &str, meta: &mut Metadata) -> Result<(), Error> {
    let doc = parse_xml(xml)?;
    let get = |name: &str| {
        let text = doc.descendants().find(|n| n.tag_name().name() == name)?.text()?.trim();
        (!text.is_empty()).then(|| text.to_string())
    };
    if meta.title.is_empty()
        && let Some(title) = get("title")
    {
        meta.title = title;
    }
    // « creator » est le dernier à avoir enregistré le fichier : parfois le correcteur.
    let author = get("initial-creator").or_else(|| get("creator"));
    if meta.author.is_empty()
        && let Some(author) = author.filter(|a| !is_generic_author(a))
    {
        meta.author = author;
    }
    Ok(())
}

/// Importe un fichier .odt (son contenu binaire).
pub fn import_odt(bytes: &[u8]) -> Result<Book, Error> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes))
        .map_err(|_| Error::Import(crate::tr!("ce fichier n'est pas un document LibreOffice (.odt) valide")))?;
    if read_entry(&mut zip, "META-INF/manifest.xml")?.is_some_and(|m| m.contains("encryption-data")) {
        return Err(Error::Import(crate::tr!(
            "ce document est protégé par un mot de passe : enregistrez-en une copie sans mot de passe depuis LibreOffice"
        )));
    }
    let content = read_entry(&mut zip, "content.xml")?
        .ok_or_else(|| Error::Import(crate::tr!("ce fichier n'est pas un document LibreOffice (.odt) valide")))?;
    let content = parse_xml(&content)?;

    let mut styles = Styles::default();
    if let Some(xml) = read_entry(&mut zip, "styles.xml")? {
        styles.read(&parse_xml(&xml)?);
    }
    styles.read(&content);

    let sources: HashSet<&str> =
        content.descendants().filter(|n| is(n, DRAW, "image")).filter_map(|n| n.attribute((XLINK, "href"))).collect();
    let mut images = HashMap::new();
    for href in sources {
        let entry = href.strip_prefix("./").unwrap_or(href);
        if let Ok(mut file) = zip.by_name(entry) {
            let mut data = Vec::new();
            file.read_to_end(&mut data)?;
            images.insert(entry.to_string(), crate::reimport::fnv1a32(&data));
        }
    }

    let mut metadata = Metadata::default();
    if let Some(language) = &styles.language {
        metadata.language = simplify_language(language);
    }
    let body = content
        .descendants()
        .find(|n| is(n, OFFICE, "text"))
        .ok_or_else(|| Error::Import(crate::tr!("document LibreOffice sans texte")))?;
    let mut paras = Vec::new();
    read_blocks(body, &Ctx { styles, images }, &mut paras);

    let mut book = build_book(paras, metadata);
    if let Some(xml) = read_entry(&mut zip, "meta.xml")? {
        apply_meta(&xml, &mut book.metadata)?;
    }
    Ok(book)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Block, plain_text};

    /// Un .odt minimal, avec les styles et le texte donnés.
    fn odt(styles: &str, body: &str, others: &[(&str, &[u8])]) -> Vec<u8> {
        let ns = format!(
            "xmlns:office=\"{OFFICE}\" xmlns:style=\"{STYLE}\" xmlns:text=\"{TEXT}\" xmlns:table=\"{TABLE}\" \
             xmlns:draw=\"{DRAW}\" xmlns:svg=\"{SVG}\" xmlns:fo=\"{FO}\" xmlns:xlink=\"{XLINK}\" \
             xmlns:dc=\"http://purl.org/dc/elements/1.1/\""
        );
        let content = format!(
            "<office:document-content {ns}><office:automatic-styles>{styles}</office:automatic-styles>\
             <office:body><office:text>{body}</office:text></office:body></office:document-content>"
        );
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, data) in [("content.xml", content.as_bytes())].into_iter().chain(others.iter().copied()) {
            zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            std::io::Write::write_all(&mut zip, data).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn names_and_lengths() {
        assert_eq!(style_name("Heading_20_1"), "heading 1");
        assert_eq!(style_name("mon_style"), "mon_style");
        assert_eq!(style_name("Texte_é_20_x"), "texte_é x");
        assert_eq!(centimetres("2in"), Some(5.08));
        assert_eq!(centimetres("50%"), None);
        assert_eq!(percent_decode("mes%20images/%C3%A9t%C3%A9 100%.png"), "mes images/été 100%.png");
    }

    #[test]
    fn text_as_libreoffice_writes_it() {
        let styles = r#"<style:style style:name="P1" style:family="paragraph" style:parent-style-name="Heading_20_1"/>
            <style:style style:name="P2" style:family="paragraph" style:parent-style-name="Standard"><style:paragraph-properties fo:text-align="center"/></style:style>
            <style:style style:name="P3" style:family="paragraph" style:parent-style-name="Horizontal_20_Line"/>
            <style:style style:name="T1" style:family="text"><style:text-properties fo:font-style="italic"/></style:style>
            <style:style style:name="T2" style:family="text"><style:text-properties fo:font-weight="700" fo:font-variant="small-caps"/></style:style>"#;
        let body = r#"<text:tracked-changes><text:changed-region><text:deletion><text:p>Effacé.</text:p></text:deletion></text:changed-region></text:tracked-changes>
            <text:table-of-content><text:index-body><text:p>Chapitre 1 .... 3</text:p></text:index-body></text:table-of-content>
            <text:h text:style-name="P1" text:outline-level="1">Chapitre 1<text:s/>: Départ</text:h>
            <text:p text:style-name="Standard">Il <text:span text:style-name="T1">était <text:span text:style-name="T2">une</text:span></text:span>
              fois<text:note text:note-class="footnote"><text:note-citation>1</text:note-citation><text:note-body><text:p>Une note.</text:p><text:p>Suite.</text:p></text:note-body></text:note><office:annotation><dc:creator>C</dc:creator><text:p>À revoir</text:p></office:annotation>, <text:a xlink:href="https://exemple.fr/">ici</text:a><text:a xlink:href="\#plus-bas">.</text:a></text:p>
            <text:p text:style-name="P3"/>
            <text:list><text:list-item><text:p text:style-name="P2">Au centre<text:line-break/>deux</text:p></text:list-item></text:list>
            <text:p text:style-name="Quotations">Citation.</text:p>"#
            .replace("\\#", "#");
        let book = import_odt(&odt(styles, &body, &[])).unwrap();
        assert_eq!(book.chapters.len(), 1);
        let chapter = &book.chapters[0];
        assert_eq!((chapter.title.as_deref(), chapter.numbered), (Some("Départ"), true));
        let blocks = &chapter.blocks;
        assert_eq!(blocks[0].plain_text(), "Il était une fois\u{FFFC}, ici.");
        let inlines = blocks[0].inlines().unwrap();
        assert!(inlines.contains(&Inline::styled("était ", true, false, false)));
        assert!(inlines.contains(&Inline::styled("une", true, true, true)));
        let note = inlines.iter().find_map(|i| if let Inline::Note { inlines } = i { Some(inlines) } else { None });
        assert_eq!(plain_text(note.unwrap()), "Une note.\nSuite.");
        let links: Vec<&str> = inlines
            .iter()
            .filter_map(|i| match i {
                Inline::Text { text, link: Some(Link::Url(_)), .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(links, ["ici"], "un lien interne n'est pas gardé");
        assert!(matches!(blocks[1], Block::SceneBreak));
        assert!(
            matches!(&blocks[2], Block::Paragraph { align: Align::Center, inlines } if inlines.contains(&Inline::Break))
        );
        assert!(matches!(blocks[3], Block::Quote { .. }));
        assert_eq!(blocks.len(), 4);
    }

    #[test]
    fn captioned_and_linked_pictures() {
        let body = r#"<text:h text:outline-level="1">Un</text:h>
            <text:p>Avant <draw:frame svg:width="8.5cm"><draw:text-box><text:p text:style-name="Illustration"><draw:frame style:rel-width="100%" svg:width="8.5cm"><draw:image xlink:href="Pictures/a.png"/><svg:desc>Une carte</svg:desc></draw:frame>Illustration <text:sequence>1</text:sequence>: L'île</text:p></draw:text-box></draw:frame>après.</text:p>
            <text:p><draw:frame svg:width="8.5cm"><draw:image xlink:href="../mes%20photos/b.jpg"/></draw:frame></text:p>"#;
        let book = import_odt(&odt("", body, &[("Pictures/a.png", b"image")])).unwrap();
        let blocks = &book.chapters[0].blocks;
        assert_eq!(blocks[0].plain_text(), "Avant après.");
        let Block::Image(a) = &blocks[1] else { panic!("{blocks:?}") };
        assert_eq!((a.path.as_str(), a.alt.as_deref()), ("#Pictures/a.png", Some("Une carte")));
        assert_eq!(a.caption.as_deref(), Some("Illustration 1: L'île"));
        assert!(a.digest.is_some());
        let Block::Image(b) = &blocks[2] else { panic!("{blocks:?}") };
        assert_eq!((b.path.as_str(), b.width), ("mes photos/b.jpg", 50));
    }

    #[test]
    fn unusable_files_are_explained() {
        let locked = odt("", "", &[("META-INF/manifest.xml", b"<m><manifest:encryption-data/></m>")]);
        assert!(import_odt(&locked).unwrap_err().to_string().contains("mot de passe"));
        assert!(import_odt(b"pas une archive").is_err());
    }
}
