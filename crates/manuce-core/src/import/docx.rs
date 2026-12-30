//! Import des manuscrits Word (.docx).
//!
//! On lit directement le XML du document (WordprocessingML). On garde ce qui
//! compte pour un livre : titres, paragraphes, italique, gras, petites
//! capitales, alignement centré, retours à la ligne et citations. Les
//! modifications suivies sont acceptées (le texte supprimé est ignoré).
//! Les images restent dans le document : le livre note où les trouver
//! (`#word/media/image1.png`, voir [`crate::images`]).

use std::collections::HashMap;
use std::io::{Cursor, Read};

use roxmltree::{Document, Node, ParsingOptions};

use super::structure::{RawKind, RawPara, build_book, clean_inlines};
use crate::Error;
use crate::model::{Align, Book, Inline, Link, Metadata, Picture, plain_text, primary_language};

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const WP: &str = "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing";
const MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";

fn is_w(node: &Node, name: &str) -> bool {
    node.is_element() && node.tag_name().namespace() == Some(W) && node.tag_name().name() == name
}

fn child<'a, 'i>(node: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    node.children().find(|n| is_w(n, name))
}

fn val<'a>(node: Node<'a, '_>) -> Option<&'a str> {
    node.attribute((W, "val"))
}

/// Propriété « bascule » de Word (`<w:i/>`, `<w:i w:val="false"/>`…).
fn toggle(node: Option<Node>) -> Option<bool> {
    node.map(|n| !matches!(val(n), Some("false" | "0" | "off" | "none")))
}

pub(super) fn parse_xml(xml: &str) -> Result<Document<'_>, Error> {
    Ok(Document::parse_with_options(xml, ParsingOptions { allow_dtd: true, ..ParsingOptions::default() })?)
}

/// Mise en forme d'un passage ; `None` : rien de précisé, le style décide.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct RunFormat {
    pub italic: Option<bool>,
    pub bold: Option<bool>,
    pub small_caps: Option<bool>,
}

impl RunFormat {
    fn from_rpr(rpr: Option<Node>) -> RunFormat {
        match rpr {
            None => RunFormat::default(),
            Some(r) => RunFormat {
                italic: toggle(child(r, "i")),
                bold: toggle(child(r, "b")),
                small_caps: toggle(child(r, "smallCaps")),
            },
        }
    }

    /// Les valeurs définies ici l'emportent sur celles de `base`.
    pub fn over(self, base: RunFormat) -> RunFormat {
        RunFormat {
            italic: self.italic.or(base.italic),
            bold: self.bold.or(base.bold),
            small_caps: self.small_caps.or(base.small_caps),
        }
    }
}

#[derive(Debug, Clone, Default)]
struct StyleInfo {
    name: String,
    based_on: Option<String>,
    outline_level: Option<u8>,
    run: RunFormat,
    align: Option<Align>,
}

#[derive(Debug, Default)]
struct Styles {
    map: HashMap<String, StyleInfo>,
    language: Option<String>,
}

fn align_from(jc: Option<&str>) -> Option<Align> {
    match jc? {
        "center" => Some(Align::Center),
        "right" | "end" => Some(Align::Right),
        _ => None, // gauche ou justifié : le thème décide
    }
}

impl Styles {
    fn parse(xml: &str) -> Result<Styles, Error> {
        let doc = parse_xml(xml)?;
        let mut styles = Styles::default();
        for node in doc.descendants() {
            if is_w(&node, "style") {
                let Some(id) = node.attribute((W, "styleId")) else { continue };
                let ppr = child(node, "pPr");
                let info = StyleInfo {
                    name: child(node, "name").and_then(val).unwrap_or_default().to_lowercase(),
                    based_on: child(node, "basedOn").and_then(val).map(str::to_string),
                    outline_level: ppr.and_then(|p| child(p, "outlineLvl")).and_then(val).and_then(|v| v.parse().ok()),
                    run: RunFormat::from_rpr(child(node, "rPr")),
                    align: align_from(ppr.and_then(|p| child(p, "jc")).and_then(val)),
                };
                styles.map.insert(id.to_string(), info);
            } else if is_w(&node, "docDefaults") {
                styles.language = node.descendants().find(|n| is_w(n, "lang")).and_then(val).map(str::to_string);
            }
        }
        Ok(styles)
    }

    /// Chaîne d'héritage d'un style (le style lui-même, puis ses parents).
    fn chain<'a>(&'a self, id: Option<&'a str>) -> Vec<(&'a str, &'a StyleInfo)> {
        let mut out = Vec::new();
        let mut cur = id;
        while let Some(id) = cur {
            if out.len() > 12 {
                break;
            }
            match self.map.get_key_value(id) {
                Some((k, info)) => {
                    out.push((k.as_str(), info));
                    cur = info.based_on.as_deref();
                }
                None => {
                    out.push((id, &EMPTY_STYLE));
                    break;
                }
            }
        }
        out
    }

    fn para_kind(&self, style: Option<&str>, direct_outline: Option<u8>) -> RawKind {
        if let Some(l) = direct_outline.filter(|l| *l < 9) {
            return RawKind::Heading(l + 1);
        }
        for (id, info) in self.chain(style) {
            let name = info.name.as_str();
            let id_lower = id.to_lowercase();
            if name == "title" || id_lower == "title" || id_lower == "titre" {
                return RawKind::Title;
            }
            if name == "subtitle" || id_lower == "subtitle" || id_lower == "sous-titre" {
                return RawKind::Subtitle;
            }
            if let Some(n) = name.strip_prefix("heading ").and_then(|n| n.trim().parse::<u8>().ok()) {
                return RawKind::Heading(n);
            }
            for prefix in ["heading", "titre", "berschrift", "titolo", "ttulo"] {
                if let Some(n) = id_lower.strip_prefix(prefix).and_then(|n| n.parse::<u8>().ok()) {
                    return RawKind::Heading(n);
                }
            }
            if matches!(name, "caption" | "légende") {
                return RawKind::Caption;
            }
            // « Quotations » : le style de LibreOffice, enregistré en .docx.
            if matches!(name, "quotations" | "quote" | "intense quote" | "block text" | "citation" | "citation intense")
            {
                return RawKind::Quote;
            }
            if let Some(l) = info.outline_level.filter(|l| *l < 9) {
                return RawKind::Heading(l + 1);
            }
        }
        RawKind::Normal
    }

    fn run_format(&self, style: Option<&str>) -> RunFormat {
        self.chain(style).iter().fold(RunFormat::default(), |acc, (_, info)| acc.over(info.run))
    }

    fn align(&self, style: Option<&str>) -> Option<Align> {
        self.chain(style).iter().find_map(|(_, info)| info.align)
    }
}

static EMPTY_STYLE: StyleInfo = StyleInfo {
    name: String::new(),
    based_on: None,
    outline_level: None,
    run: RunFormat { italic: None, bold: None, small_caps: None },
    align: None,
};

/// Ce qu'il faut connaître du document pour lire un paragraphe.
struct Ctx<'a> {
    styles: &'a Styles,
    /// Relations du document (`rId` → adresse des liens externes).
    rels: HashMap<String, String>,
    /// Notes de bas de page et de fin : identifiant Word → texte.
    footnotes: HashMap<String, Vec<Inline>>,
    endnotes: HashMap<String, Vec<Inline>>,
    /// Images du document : `rId` → image prête à placer.
    images: HashMap<String, Picture>,
    /// Largeur du texte dans le document (en EMU, l'unité des images de Word).
    text_width: f64,
}

/// Lit les notes (`word/footnotes.xml` ou `word/endnotes.xml`, balise
/// `footnote` ou `endnote`). Les séparateurs que Word y range sont ignorés ;
/// une note de plusieurs paragraphes garde des retours à la ligne.
fn parse_notes(xml: &str, tag: &str, ctx: &Ctx) -> Result<HashMap<String, Vec<Inline>>, Error> {
    let doc = parse_xml(xml)?;
    let mut out = HashMap::new();
    for note in doc.descendants().filter(|n| is_w(n, tag)) {
        if note.attribute((W, "type")).is_some_and(|t| t != "normal") {
            continue;
        }
        let Some(id) = note.attribute((W, "id")) else { continue };
        let mut paras = Vec::new();
        collect_paragraphs(note, ctx, &mut paras);
        out.insert(id.to_string(), note_text(paras));
    }
    Ok(out)
}

/// Le texte d'une note : ses paragraphes, séparés par des retours à la ligne.
pub(super) fn note_text(paras: Vec<RawPara>) -> Vec<Inline> {
    let mut inlines = Vec::new();
    for p in paras.into_iter().filter(|p| !p.inlines.is_empty()) {
        if !inlines.is_empty() {
            inlines.push(Inline::Break);
        }
        inlines.extend(p.inlines);
    }
    clean_inlines(inlines)
}

/// Lit `word/_rels/document.xml.rels` : les cibles des liens externes.
fn parse_rels(xml: &str) -> Result<HashMap<String, String>, Error> {
    let doc = parse_xml(xml)?;
    Ok(doc
        .descendants()
        .filter(|n| n.tag_name().name() == "Relationship" && n.attribute("TargetMode") == Some("External"))
        .filter_map(|n| Some((n.attribute("Id")?.to_string(), n.attribute("Target")?.to_string())))
        .collect())
}

/// Les images liées au document, avec leur empreinte.
fn parse_images(xml: &str, zip: &mut zip::ZipArchive<Cursor<&[u8]>>) -> Result<HashMap<String, Picture>, Error> {
    let doc = parse_xml(xml)?;
    let mut out = HashMap::new();
    for n in doc.descendants().filter(|n| n.tag_name().name() == "Relationship") {
        let is_image = n.attribute("Type").is_some_and(|t| t.ends_with("/image"));
        if !is_image || n.attribute("TargetMode") == Some("External") {
            continue;
        }
        let (Some(id), Some(target)) = (n.attribute("Id"), n.attribute("Target")) else { continue };
        // Relatif au dossier « word », sauf s'il commence par « / ».
        let entry = target.strip_prefix('/').map_or_else(|| format!("word/{target}"), str::to_string);
        let mut data = Vec::new();
        if let Ok(mut file) = zip.by_name(&entry) {
            file.read_to_end(&mut data)?;
        }
        let mut picture = Picture::new(format!("#{entry}"));
        picture.digest = Some(crate::reimport::fnv1a32(&data));
        out.insert(id.to_string(), picture);
    }
    Ok(out)
}

/// Largeur du texte (page moins marges) de la première section du document, en EMU.
fn text_width(body: Node) -> f64 {
    const EMU_PER_TWIP: f64 = 635.0;
    let section = body.descendants().find(|n| is_w(n, "sectPr"));
    let get = |tag: &str, name: &str| -> Option<f64> { child(section?, tag)?.attribute((W, name))?.parse().ok() };
    let page = get("pgSz", "w").unwrap_or(11906.0);
    let margins = get("pgMar", "left").unwrap_or(1417.0) + get("pgMar", "right").unwrap_or(1417.0);
    (page - margins).max(1000.0) * EMU_PER_TWIP
}

/// Les images d'un dessin Word (`w:drawing`) ou d'un ancien format (`w:pict`).
fn drawing_images(node: Node, ctx: &Ctx) -> Vec<Picture> {
    let text = |s: Option<&str>| s.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    let frame = node.descendants().find(|n| n.has_tag_name((WP, "docPr")));
    let alt = text(frame.and_then(|n| n.attribute("descr")));
    let extent = node.descendants().find(|n| n.has_tag_name((WP, "extent")));
    let width = extent.and_then(|n| n.attribute("cx")).and_then(|v| v.parse::<f64>().ok());
    node.descendants()
        .filter_map(|n| match n.tag_name().name() {
            "blip" if n.tag_name().namespace() == Some(A) => n.attribute((REL, "embed")),
            "imagedata" => n.attribute((REL, "id")),
            _ => None,
        })
        .filter_map(|id| ctx.images.get(id))
        .map(|picture| {
            let mut picture = picture.clone();
            picture.alt.clone_from(&alt);
            if let Some(cx) = width {
                picture.width = (cx / ctx.text_width * 100.0).round().clamp(10.0, 100.0) as u8;
            }
            picture
        })
        .collect()
}

/// L'adresse d'une instruction de champ `HYPERLINK "https://…"` (sans `\l`, lien interne).
fn hyperlink_instr(instr: &str) -> Option<String> {
    let rest = instr.trim().strip_prefix("HYPERLINK")?.trim();
    if rest.starts_with("\\l") {
        return None;
    }
    let url = rest
        .strip_prefix('"')
        .and_then(|r| r.split('"').next())
        .unwrap_or_else(|| rest.split_whitespace().next().unwrap_or(""));
    web_link(url)
}

/// Garde les liens web et courriel ; ignore les liens internes au document.
pub(super) fn web_link(url: &str) -> Option<String> {
    let url = url.trim();
    let lower = url.to_lowercase();
    (lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:"))
        .then(|| url.to_string())
}

/// Le contenu d'un paragraphe, à mesure qu'on le lit.
pub(super) struct RunCollector {
    pub inlines: Vec<Inline>,
    /// Lien en cours (élément `w:hyperlink` ou champ HYPERLINK).
    pub link: Option<Link>,
    /// Champs Word ouverts : instruction, et s'ils ont posé un lien.
    fields: Vec<(String, bool)>,
    /// Images rencontrées avant le texte du paragraphe, et ensuite.
    images_before: Vec<RawPara>,
    images_after: Vec<RawPara>,
}

impl RunCollector {
    pub fn new() -> RunCollector {
        RunCollector {
            inlines: Vec::new(),
            link: None,
            fields: Vec::new(),
            images_before: Vec::new(),
            images_after: Vec::new(),
        }
    }

    /// Dans Manuce, une image est un bloc : celle qui se trouve au milieu d'un
    /// paragraphe est placée juste après lui.
    pub fn push_images(&mut self, images: Vec<Picture>) {
        self.push_blocks(images.into_iter().map(RawPara::image).collect());
    }

    /// De même pour ce qui accompagne l'image (sa légende).
    pub fn push_blocks(&mut self, blocks: Vec<RawPara>) {
        let started = !plain_text(&self.inlines).trim().is_empty();
        if started { &mut self.images_after } else { &mut self.images_before }.extend(blocks);
    }

    /// Le paragraphe, entouré des images qu'il contenait.
    pub fn finish(mut self, kind: RawKind, align: Align, out: &mut Vec<RawPara>) {
        if matches!(kind, RawKind::Heading(_) | RawKind::Title) {
            // Une image dans un titre appartient à la section qu'il ouvre.
            self.images_after.splice(0..0, std::mem::take(&mut self.images_before));
        }
        out.extend(self.images_before);
        out.push(RawPara { align, ..RawPara::new(kind, self.inlines) });
        out.extend(self.images_after);
    }

    pub fn push_text(&mut self, text: &str, fmt: RunFormat) {
        let mut inline = Inline::styled(
            text,
            fmt.italic.unwrap_or(false),
            fmt.bold.unwrap_or(false),
            fmt.small_caps.unwrap_or(false),
        );
        if let Inline::Text { link, .. } = &mut inline {
            link.clone_from(&self.link);
        }
        self.inlines.push(inline);
    }
}

fn walk_runs(node: Node, ctx: &Ctx, para_fmt: RunFormat, out: &mut RunCollector) {
    for n in node.children().filter(|n| n.is_element() && n.tag_name().namespace() == Some(W)) {
        match n.tag_name().name() {
            "r" => parse_run(n, ctx, para_fmt, out),
            "hyperlink" => {
                let target = n.attribute((REL, "id")).and_then(|id| ctx.rels.get(id)).and_then(|url| web_link(url));
                let outer = out.link.take();
                out.link = target.map(Link::Url).or_else(|| outer.clone());
                walk_runs(n, ctx, para_fmt, out);
                out.link = outer;
            }
            "fldSimple" => {
                let target = n.attribute((W, "instr")).and_then(hyperlink_instr);
                let outer = out.link.take();
                out.link = target.map(Link::Url).or_else(|| outer.clone());
                walk_runs(n, ctx, para_fmt, out);
                out.link = outer;
            }
            "smartTag" | "ins" | "sdt" | "sdtContent" | "customXml" | "moveTo" | "bdo" | "dir" => {
                walk_runs(n, ctx, para_fmt, out)
            }
            // del, moveFrom, pPr, bookmarkStart, proofErr, commentRangeStart…
            _ => {}
        }
    }
}

fn parse_run(run: Node, ctx: &Ctx, para_fmt: RunFormat, out: &mut RunCollector) {
    let styles = ctx.styles;
    let rpr = child(run, "rPr");
    let char_style = rpr.and_then(|r| child(r, "rStyle")).and_then(val);
    let fmt = RunFormat::from_rpr(rpr).over(styles.run_format(char_style)).over(para_fmt);
    let mut text = String::new();
    for n in run.children().filter(Node::is_element) {
        // Contenu proposé en deux versions : la récente, sinon l'ancienne.
        if n.tag_name().namespace() == Some(MC) && n.tag_name().name() == "AlternateContent" {
            out.push_text(&std::mem::take(&mut text), fmt);
            let found = n.children().map(|version| drawing_images(version, ctx)).find(|images| !images.is_empty());
            out.push_images(found.unwrap_or_default());
            continue;
        }
        if n.tag_name().namespace() != Some(W) {
            continue;
        }
        match n.tag_name().name() {
            "drawing" | "pict" => {
                out.push_text(&std::mem::take(&mut text), fmt);
                out.push_images(drawing_images(n, ctx));
            }
            "t" => text.push_str(n.text().unwrap_or("")),
            // Champs complexes : HYPERLINK "adresse" … texte affiché …
            "fldChar" => {
                out.push_text(&std::mem::take(&mut text), fmt);
                match n.attribute((W, "fldCharType")) {
                    Some("begin") => out.fields.push((String::new(), false)),
                    Some("separate") => {
                        if let Some((instr, set)) = out.fields.last_mut()
                            && let Some(url) = hyperlink_instr(instr)
                        {
                            out.link = Some(Link::Url(url));
                            *set = true;
                        }
                    }
                    Some("end") => {
                        if let Some((_, true)) = out.fields.pop() {
                            out.link = None;
                        }
                    }
                    _ => {}
                }
            }
            "instrText" => {
                if let Some((instr, _)) = out.fields.last_mut() {
                    instr.push_str(n.text().unwrap_or(""));
                }
            }
            // Appel de note : la note prend place à cet endroit du texte.
            "footnoteReference" | "endnoteReference" => {
                out.push_text(&std::mem::take(&mut text), fmt);
                let notes = if n.tag_name().name() == "footnoteReference" { &ctx.footnotes } else { &ctx.endnotes };
                if let Some(note) = n.attribute((W, "id")).and_then(|id| notes.get(id)) {
                    out.inlines.push(Inline::Note { inlines: note.clone() });
                }
            }
            "tab" => text.push('\t'),
            "noBreakHyphen" => text.push('\u{2011}'),
            "softHyphen" => text.push('\u{00AD}'),
            "br" | "cr"
                // Les sauts de page ou de colonne ne servent à rien dans un livre recomposé.
                if !matches!(n.attribute((W, "type")), Some("page" | "column")) => {
                    out.push_text(&std::mem::take(&mut text), fmt);
                    out.inlines.push(Inline::Break);
                }
            _ => {}
        }
    }
    out.push_text(&text, fmt);
}

/// Un paragraphe, et les images qu'il contient.
fn parse_paragraph(p: Node, ctx: &Ctx, out: &mut Vec<RawPara>) {
    let styles = ctx.styles;
    let ppr = child(p, "pPr");
    let style = ppr.and_then(|n| child(n, "pStyle")).and_then(val);
    let outline = ppr.and_then(|n| child(n, "outlineLvl")).and_then(val).and_then(|v| v.parse().ok());
    let kind = styles.para_kind(style, outline);
    let align =
        align_from(ppr.and_then(|n| child(n, "jc")).and_then(val)).or_else(|| styles.align(style)).unwrap_or_default();
    // Pour les titres et citations, la mise en forme du style (gras, couleur,
    // italique) est celle de Word : c'est au thème de décider. On ne garde que
    // la mise en forme appliquée directement au texte.
    let para_fmt = match kind {
        RawKind::Normal => styles.run_format(style),
        _ => RunFormat::default(),
    };
    let mut collector = RunCollector::new();
    walk_runs(p, ctx, para_fmt, &mut collector);
    collector.finish(kind, align, out);
}

fn collect_paragraphs(node: Node, ctx: &Ctx, out: &mut Vec<RawPara>) {
    for n in node.children().filter(|n| n.is_element() && n.tag_name().namespace() == Some(W)) {
        match n.tag_name().name() {
            "p" => parse_paragraph(n, ctx, out),
            "tbl" | "tr" | "tc" | "sdt" | "sdtContent" | "customXml" | "ins" | "smartTag" => {
                collect_paragraphs(n, ctx, out)
            }
            _ => {}
        }
    }
}

pub(super) fn read_entry(zip: &mut zip::ZipArchive<Cursor<&[u8]>>, name: &str) -> Result<Option<String>, Error> {
    let mut file = match zip.by_name(name) {
        Ok(f) => f,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let mut s = String::new();
    file.read_to_string(&mut s)?;
    Ok(Some(s))
}

/// Auteurs « par défaut » que Word inscrit tout seul et qu'il ne faut pas reprendre.
pub(super) fn is_generic_author(name: &str) -> bool {
    let n = name.trim().to_lowercase();
    n.is_empty()
        || n.contains("microsoft")
        || n.contains("utilisateur")
        || matches!(n.as_str(), "user" | "author" | "auteur" | "unknown" | "python-docx" | "apache poi" | "admin")
}

fn apply_core_properties(xml: &str, meta: &mut Metadata) -> Result<(), Error> {
    let doc = parse_xml(xml)?;
    for n in doc.descendants().filter(|n| n.is_element()) {
        let text = n.text().unwrap_or("").trim();
        match n.tag_name().name() {
            "title" if meta.title.is_empty() && !text.is_empty() && !text.to_lowercase().starts_with("document") => {
                meta.title = text.to_string()
            }
            "creator" if meta.author.is_empty() && !is_generic_author(text) => meta.author = text.to_string(),
            _ => {}
        }
    }
    Ok(())
}

/// Simplifie `fr-FR` en `fr`, mais garde `fr-CH`, `en-GB`…
pub(super) fn simplify_language(tag: &str) -> String {
    let primary = primary_language(tag);
    match crate::model::region(tag) {
        Some(region) if region.to_lowercase() != primary && !(primary == "en" && region == "US") => {
            format!("{primary}-{region}")
        }
        _ => primary,
    }
}

/// Importe un fichier .docx (son contenu binaire).
pub fn import_docx(bytes: &[u8]) -> Result<Book, Error> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes))
        .map_err(|_| Error::Import(crate::tr!("ce fichier n'est pas un document Word (.docx) valide")))?;
    let document = read_entry(&mut zip, "word/document.xml")?
        .ok_or_else(|| Error::Import(crate::tr!("document Word incomplet : word/document.xml introuvable")))?;
    let styles = match read_entry(&mut zip, "word/styles.xml")? {
        Some(xml) => Styles::parse(&xml)?,
        None => Styles::default(),
    };

    let mut metadata = Metadata::default();
    if let Some(lang) = &styles.language {
        metadata.language = simplify_language(lang);
    }

    let doc = parse_xml(&document)?;
    let body = doc
        .descendants()
        .find(|n| is_w(n, "body"))
        .ok_or_else(|| Error::Import(crate::tr!("document Word sans contenu")))?;
    let rels = match read_entry(&mut zip, "word/_rels/document.xml.rels")? {
        Some(xml) => parse_rels(&xml)?,
        None => HashMap::new(),
    };
    // Les notes d'abord (avec leurs propres liens), pour les placer à leur appel.
    let note_ctx = |rels_name: &str, zip: &mut zip::ZipArchive<Cursor<&[u8]>>| -> Result<Ctx, Error> {
        let rels = match read_entry(zip, rels_name)? {
            Some(xml) => parse_rels(&xml)?,
            None => HashMap::new(),
        };
        Ok(Ctx {
            styles: &styles,
            rels,
            footnotes: HashMap::new(),
            endnotes: HashMap::new(),
            images: HashMap::new(),
            text_width: text_width(body),
        })
    };
    let footnotes = match read_entry(&mut zip, "word/footnotes.xml")? {
        Some(xml) => parse_notes(&xml, "footnote", &note_ctx("word/_rels/footnotes.xml.rels", &mut zip)?)?,
        None => HashMap::new(),
    };
    let endnotes = match read_entry(&mut zip, "word/endnotes.xml")? {
        Some(xml) => parse_notes(&xml, "endnote", &note_ctx("word/_rels/endnotes.xml.rels", &mut zip)?)?,
        None => HashMap::new(),
    };
    let images = match read_entry(&mut zip, "word/_rels/document.xml.rels")? {
        Some(xml) => parse_images(&xml, &mut zip)?,
        None => HashMap::new(),
    };
    let ctx = Ctx { styles: &styles, rels, footnotes, endnotes, images, text_width: text_width(body) };
    let mut paras = Vec::new();
    collect_paragraphs(body, &ctx, &mut paras);

    let mut book = build_book(paras, metadata);
    if let Some(core) = read_entry(&mut zip, "docProps/core.xml")? {
        apply_core_properties(&core, &mut book.metadata)?;
    }
    Ok(book)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_tags() {
        assert_eq!(simplify_language("fr-FR"), "fr");
        assert_eq!(simplify_language("fr-CH"), "fr-CH");
        assert_eq!(simplify_language("en-US"), "en");
        assert_eq!(simplify_language("en-GB"), "en-GB");
    }

    #[test]
    fn generic_authors() {
        assert!(is_generic_author("Microsoft Office User"));
        assert!(is_generic_author("Utilisateur de Microsoft Office"));
        assert!(!is_generic_author("Marie Curie"));
    }

    /// Un .docx minimal : le corps du document et, au besoin, d'autres parties.
    pub(crate) fn minimal_docx(body: &str, parts: &[(&str, &str)]) -> Vec<u8> {
        use zip::write::SimpleFileOptions;
        let mut buf = Cursor::new(Vec::new());
        let mut zip = zip::ZipWriter::new(&mut buf);
        let doc = format!(
            "<?xml version=\"1.0\"?><w:document xmlns:w=\"{W}\" xmlns:r=\"{REL}\"><w:body>{body}</w:body></w:document>"
        );
        for (name, content) in [("word/document.xml", doc.as_str())].into_iter().chain(parts.iter().copied()) {
            zip.start_file(name, SimpleFileOptions::default()).unwrap();
            std::io::Write::write_all(&mut zip, content.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
        buf.into_inner()
    }

    fn links_of(book: &Book) -> Vec<(String, Option<Link>)> {
        book.chapters
            .iter()
            .flat_map(|c| c.blocks.iter())
            .filter_map(|b| b.inlines())
            .flatten()
            .filter_map(|i| match i {
                Inline::Text { text, link, .. } => Some((text.clone(), link.clone())),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn hyperlinks() {
        let body = r#"<w:p><w:r><w:t xml:space="preserve">Lisez la </w:t></w:r>
            <w:hyperlink r:id="rId9"><w:r><w:t>suite</w:t></w:r></w:hyperlink>
            <w:r><w:t xml:space="preserve"> ou écrivez-</w:t></w:r>
            <w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> HYPERLINK "mailto:moi@exemple.fr" </w:instrText></w:r>
            <w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>moi</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r>
            <w:hyperlink w:anchor="_Toc1"><w:r><w:t>.</w:t></w:r></w:hyperlink></w:p>"#;
        let rels = r#"<?xml version="1.0"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
            <Relationship Id="rId9" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="https://exemple.fr/tome-2" TargetMode="External"/></Relationships>"#;
        let book = import_docx(&minimal_docx(body, &[("word/_rels/document.xml.rels", rels)])).unwrap();
        let links = links_of(&book);
        let url = |t: &str| links.iter().find(|(text, _)| text == t).and_then(|(_, l)| l.clone());
        assert_eq!(url("suite"), Some(Link::Url("https://exemple.fr/tome-2".into())));
        assert_eq!(url("moi"), Some(Link::Url("mailto:moi@exemple.fr".into())));
        assert_eq!(url(" ou écrivez-"), None);
        assert_eq!(links.last().unwrap().1, None, "lien interne ignoré");
    }

    #[test]
    fn libreoffice_quotations() {
        let styles = format!(
            "<w:styles xmlns:w=\"{W}\"><w:style w:type=\"paragraph\" w:styleId=\"Quotations\"><w:name w:val=\"Quotations\"/></w:style></w:styles>"
        );
        let body = r#"<w:p><w:pPr><w:pStyle w:val="Quotations"/></w:pPr><w:r><w:t>Citation.</w:t></w:r></w:p>"#;
        let book = import_docx(&minimal_docx(body, &[("word/styles.xml", &styles)])).unwrap();
        assert!(matches!(book.chapters[0].blocks[0], crate::model::Block::Quote { .. }));
    }

    #[test]
    fn footnotes_and_endnotes() {
        let body = r#"<w:p><w:r><w:t>Il partit</w:t></w:r><w:r><w:footnoteReference w:id="2"/></w:r>
            <w:r><w:t xml:space="preserve"> au matin.</w:t></w:r><w:r><w:endnoteReference w:id="1"/></w:r></w:p>"#;
        let footnotes = r#"<?xml version="1.0"?><w:footnotes xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
            <w:footnote w:type="separator" w:id="-1"><w:p><w:r><w:separator/></w:r></w:p></w:footnote>
            <w:footnote w:id="2"><w:p><w:r><w:footnoteRef/></w:r><w:r><w:t xml:space="preserve"> Vers le </w:t></w:r><w:r><w:rPr><w:i/></w:rPr><w:t>nord</w:t></w:r></w:p></w:footnote>
            </w:footnotes>"#;
        let endnotes = r#"<?xml version="1.0"?><w:endnotes xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
            <w:endnote w:id="1"><w:p><w:r><w:t>Fin.</w:t></w:r></w:p></w:endnote></w:endnotes>"#;
        let book =
            import_docx(&minimal_docx(body, &[("word/footnotes.xml", footnotes), ("word/endnotes.xml", endnotes)]))
                .unwrap();
        let inlines = book.chapters[0].blocks[0].inlines().unwrap();
        let notes: Vec<&Vec<Inline>> = inlines
            .iter()
            .filter_map(|i| match i {
                Inline::Note { inlines } => Some(inlines),
                _ => None,
            })
            .collect();
        assert_eq!(notes.len(), 2);
        assert_eq!(crate::model::plain_text(notes[0]), "Vers le nord");
        assert!(matches!(&notes[0][1], Inline::Text { italic: true, .. }));
        assert_eq!(crate::model::plain_text(notes[1]), "Fin.");
        assert_eq!(book.chapters[0].blocks[0].plain_text(), "Il partit\u{FFFC} au matin.\u{FFFC}");
    }
}
