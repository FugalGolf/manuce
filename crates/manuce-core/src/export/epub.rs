//! Export EPUB 3 (compatible EPUB 2 grâce au fichier `toc.ncx`).
//!
//! Le fichier produit vise la validation sans erreur par EPUBCheck et
//! l'acceptation par Amazon KDP, Apple Books, Kobo et Google Play Livres.
//! Il contient aussi les métadonnées d'accessibilité attendues par l'Acte
//! européen sur l'accessibilité.

use std::io::{Cursor, Write};

use zip::CompressionMethod;
use zip::write::SimpleFileOptions;

use super::prepare::{RenderChapter, RenderData, Target, prepare, prepare_for};
use crate::Error;
use crate::model::{Align, Block, Book, ChapterKind, Inline, Link, Store};
use crate::themes;

/// Échappe un texte pour XML.
pub(crate) fn esc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

/// Notes d'une section : numérotées dans l'ordre, regroupées en fin de section.
/// Les liseuses (Kindle, Apple Books, Kobo) les affichent en fenêtre au toucher de l'appel.
pub(crate) struct Notes {
    prefix: String,
    items: Vec<String>,
}

impl Notes {
    pub(crate) fn new(prefix: &str) -> Notes {
        Notes { prefix: prefix.to_string(), items: Vec::new() }
    }

    /// Ajoute une note ; renvoie l'appel à placer dans le texte.
    fn call(&mut self, inlines: &[Inline]) -> String {
        let n = self.items.len() + 1;
        let (p, body) = (esc(&self.prefix), inlines_html(inlines, &mut Notes::new("")));
        self.items.push(format!(
            "<aside class=\"footnote\" epub:type=\"footnote\" role=\"doc-footnote\" id=\"{p}-fn{n}\">\
             <p><a class=\"note-back\" href=\"#{p}-fnref{n}\" role=\"doc-backlink\">{n}.</a> {body}</p></aside>\n"
        ));
        format!(
            "<sup class=\"noteref\"><a epub:type=\"noteref\" role=\"doc-noteref\" id=\"{p}-fnref{n}\" href=\"#{p}-fn{n}\">{n}</a></sup>"
        )
    }

    /// Les notes, à placer en fin de section.
    fn html(&self) -> String {
        if self.items.is_empty() {
            return String::new();
        }
        format!("<section class=\"footnotes\">\n{}</section>\n", self.items.concat())
    }
}

pub(crate) fn inlines_html(inlines: &[Inline], notes: &mut Notes) -> String {
    let mut out = String::new();
    for inline in inlines {
        match inline {
            Inline::Break => out.push_str("<br/>"),
            Inline::Note { inlines } => out.push_str(&notes.call(inlines)),
            Inline::Text { text, italic, bold, small_caps, lead, link } => {
                let mut s = esc(text);
                if *lead {
                    s = format!("<span class=\"lead\">{s}</span>");
                }
                if *small_caps {
                    s = format!("<span class=\"sc\">{s}</span>");
                }
                if *bold {
                    s = format!("<strong>{s}</strong>");
                }
                if *italic {
                    s = format!("<em>{s}</em>");
                }
                // Les liens boutique sont déjà résolus par `prepare` pour la boutique visée.
                if let Some(Link::Url(url)) = link {
                    s = format!("<a href=\"{}\">{s}</a>", esc(url.trim()));
                }
                out.push_str(&s);
            }
        }
    }
    out
}

/// Le premier paragraphe d'un chapitre avec une lettrine : la première lettre
/// (avec ses accents combinants) est isolée dans `span.dropcap`.
fn drop_cap_html(inlines: &[Inline], notes: &mut Notes) -> String {
    let Some(Inline::Text { text, lead: true, .. }) = inlines.first() else {
        return inlines_html(inlines, notes);
    };
    let mut end = 0;
    for (i, c) in text.char_indices() {
        if i > 0 && !('\u{0300}'..='\u{036F}').contains(&c) {
            break;
        }
        end = i + c.len_utf8();
    }
    let (letter, rest) = text.split_at(end);
    let mut tail = inlines.to_vec();
    if rest.is_empty() {
        tail.remove(0);
    } else if let Some(Inline::Text { text, .. }) = tail.first_mut() {
        *text = rest.to_string();
    }
    format!("<span class=\"dropcap\">{}</span>{}", esc(letter), inlines_html(&tail, notes))
}

fn blocks_html(blocks: &[Block], data: &RenderData, drop: bool, notes: &mut Notes) -> String {
    let mut out = String::new();
    let mut first = true;
    // La lettrine est au premier paragraphe, même après une image.
    let opening = blocks.iter().position(|b| !matches!(b, Block::Image(_)));
    for (i, block) in blocks.iter().enumerate() {
        match block {
            Block::Image(p) => {
                let class = if p.full_page { "picture full-page" } else { "picture" };
                let caption = p.caption.as_ref().map(|c| format!("\n<figcaption>{}</figcaption>", esc(c)));
                out.push_str(&format!(
                    "<figure class=\"{class}\">\n<img src=\"../{}\" alt=\"{}\" style=\"width: {}%\"/>{}\n</figure>\n",
                    p.path,
                    esc(p.alt.as_deref().unwrap_or_default()),
                    if p.full_page { 100 } else { p.width },
                    caption.unwrap_or_default()
                ));
                first = true;
            }
            Block::Paragraph { inlines, .. } if drop && Some(i) == opening => {
                out.push_str(&format!(
                    "<p class=\"first dropcap-{}\">{}</p>\n",
                    data.drop_cap_lines,
                    drop_cap_html(inlines, notes)
                ));
                first = false;
            }
            Block::Paragraph { inlines, align } => {
                let mut classes = Vec::new();
                if first {
                    classes.push("first");
                }
                match align {
                    Align::Center => classes.push("center"),
                    Align::Right => classes.push("right"),
                    Align::Left => classes.push("left"),
                    Align::Justify => {}
                }
                let class =
                    if classes.is_empty() { String::new() } else { format!(" class=\"{}\"", classes.join(" ")) };
                out.push_str(&format!("<p{class}>{}</p>\n", inlines_html(inlines, notes)));
                first = false;
            }
            Block::Heading { level, inlines } => {
                let h = (*level).clamp(2, 6);
                out.push_str(&format!("<h{h} class=\"subhead\">{}</h{h}>\n", inlines_html(inlines, notes)));
                first = true;
            }
            Block::SceneBreak => {
                let (class, symbol) = match data.scene_break_style {
                    "line" => (" scene-line", String::new()),
                    "blank" => (" scene-blank", String::new()),
                    _ if data.scene_break.chars().count() == 1 => (" scene-ornament", esc(&data.scene_break)),
                    _ => ("", esc(&data.scene_break)),
                };
                out.push_str(&format!(
                    "<div class=\"scene-break{class}\" role=\"separator\" aria-label=\"{}\"><span aria-hidden=\"true\">{symbol}</span></div>\n",
                    esc(&data.labels.scene_break),
                ));
                first = true;
            }
            Block::Quote { inlines } => {
                out.push_str(&format!("<blockquote><p>{}</p></blockquote>\n", inlines_html(inlines, notes)));
            }
        }
    }
    out
}

/// Type sémantique EPUB et rôle ARIA de chaque sorte de section.
fn semantics(kind: ChapterKind) -> (&'static str, Option<(&'static str, &'static str)>) {
    use ChapterKind::*;
    match kind {
        Chapter => ("bodymatter", Some(("chapter", "doc-chapter"))),
        Part => ("bodymatter", Some(("part", "doc-part"))),
        Volume => ("bodymatter", Some(("volume", "doc-part"))),
        Dedication => ("frontmatter", Some(("dedication", "doc-dedication"))),
        Epigraph => ("frontmatter", Some(("epigraph", "doc-epigraph"))),
        Foreword => ("frontmatter", Some(("foreword", "doc-foreword"))),
        Preface => ("frontmatter", Some(("preface", "doc-preface"))),
        Afterword => ("backmatter", Some(("afterword", "doc-afterword"))),
        Acknowledgments => ("backmatter", Some(("acknowledgments", "doc-acknowledgments"))),
        AboutAuthor | AlsoBy => ("backmatter", None),
    }
}

fn kind_class(kind: ChapterKind) -> &'static str {
    use ChapterKind::*;
    match kind {
        Chapter => "chapter",
        Part => "part",
        Volume => "part volume",
        Dedication => "dedication",
        Epigraph => "epigraph",
        Foreword => "foreword",
        Preface => "preface",
        Afterword => "afterword",
        Acknowledgments => "acknowledgments",
        AboutAuthor => "about-author",
        AlsoBy => "also-by",
    }
}

/// Le contenu `<section>` d'un chapitre.
fn chapter_section(ch: &RenderChapter, data: &RenderData) -> String {
    let (_, sem) = semantics(ch.kind);
    let attrs = match sem {
        Some((etype, role)) => format!(" epub:type=\"{etype}\" role=\"{role}\""),
        None => String::new(),
    };
    let mut s = format!("<section class=\"{}\"{attrs} id=\"{}\">\n", kind_class(ch.kind), esc(&ch.id));
    if !ch.kind.is_ornamental()
        && let Some(heading) = ch.toc_title()
    {
        s.push_str("<header class=\"chapter-head\">\n");
        if let (Some(label), Some(_)) = (&ch.label, &ch.title) {
            s.push_str(&format!("<p class=\"chapter-number\">{}</p>\n", esc(label)));
        }
        s.push_str(&format!("<h1 class=\"chapter-title\">{}</h1>\n", esc(heading)));
        if let Some(sub) = &ch.subtitle {
            s.push_str(&format!("<p class=\"chapter-subtitle\">{}</p>\n", esc(sub)));
        }
        s.push_str("</header>\n");
    }
    let mut notes = Notes::new(&ch.id);
    s.push_str(&blocks_html(&ch.blocks, data, ch.drop_cap && data.drop_cap_lines > 0, &mut notes));
    s.push_str(&notes.html());
    s.push_str("</section>\n");
    s
}

fn xhtml(data: &RenderData, title: &str, body_type: &str, body: &str, css_href: &str) -> String {
    let lang = esc(&data.meta.language_tag);
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE html>\n\
         <html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\" xml:lang=\"{lang}\" lang=\"{lang}\">\n\
         <head>\n<meta charset=\"UTF-8\"/>\n<title>{}</title>\n<link rel=\"stylesheet\" type=\"text/css\" href=\"{css_href}\"/>\n</head>\n\
         <body epub:type=\"{body_type}\">\n{body}</body>\n</html>\n",
        esc(title)
    )
}

fn title_page(data: &RenderData) -> String {
    let m = &data.meta;
    let mut s = String::from("<section class=\"titlepage\" epub:type=\"titlepage\">\n");
    s.push_str(&format!("<h1 class=\"book-title\">{}</h1>\n", esc(&m.title)));
    if let Some(sub) = &m.subtitle {
        s.push_str(&format!("<p class=\"book-subtitle\">{}</p>\n", esc(sub)));
    }
    if !m.author.is_empty() {
        s.push_str(&format!("<p class=\"book-author\">{}</p>\n", esc(&m.author)));
    }
    if let Some(p) = &m.publisher {
        s.push_str(&format!("<p class=\"book-publisher\">{}</p>\n", esc(p)));
    }
    s.push_str("</section>\n");
    s
}

fn copyright_page(data: &RenderData) -> String {
    let mut s = String::from("<section class=\"copyright\" epub:type=\"copyright-page\">\n");
    for line in &data.meta.copyright {
        s.push_str(&format!("<p>{}</p>\n", esc(line)));
    }
    s.push_str("</section>\n");
    s
}

struct Entry {
    id: String,
    href: String,
    title: String,
    in_toc: bool,
    /// Niveau dans la table des matières (voir [`RenderChapter::depth`]).
    depth: u8,
    landmark: Option<&'static str>,
}

/// Une ligne de la table des matières, avec celles qui en dépendent : les
/// chapitres d'une partie, les parties d'un tome.
struct TocNode<'a> {
    entry: &'a Entry,
    children: Vec<TocNode<'a>>,
}

impl TocNode<'_> {
    /// Nombre de niveaux, celui-ci compris.
    fn levels(&self) -> usize {
        1 + self.children.iter().map(TocNode::levels).max().unwrap_or(0)
    }
}

fn toc_tree(entries: &[Entry]) -> Vec<TocNode<'_>> {
    let mut roots: Vec<TocNode> = Vec::new();
    for entry in entries.iter().filter(|e| e.in_toc) {
        let mut level = &mut roots;
        // Sans titre, une partie n'est pas dans la table : ses chapitres remontent d'un niveau.
        for _ in 0..entry.depth {
            if level.is_empty() {
                break;
            }
            level = &mut level.last_mut().expect("niveau non vide").children;
        }
        level.push(TocNode { entry, children: Vec::new() });
    }
    roots
}

fn nav_items(nodes: &[TocNode], out: &mut String) {
    for node in nodes {
        out.push_str(&format!("<li><a href=\"{}\">{}</a>", node.entry.href, esc(&node.entry.title)));
        if !node.children.is_empty() {
            out.push_str("\n<ol>\n");
            nav_items(&node.children, out);
            out.push_str("</ol>\n");
        }
        out.push_str("</li>\n");
    }
}

fn nav_document(data: &RenderData, entries: &[Entry]) -> String {
    let mut toc = String::new();
    nav_items(&toc_tree(entries), &mut toc);
    let mut landmarks =
        format!("<li><a epub:type=\"toc\" href=\"nav.xhtml#toc\">{}</a></li>\n", esc(&data.labels.contents));
    if let Some(e) = entries.iter().find(|e| e.landmark == Some("cover")) {
        landmarks.insert_str(
            0,
            &format!("<li><a epub:type=\"cover\" href=\"{}\">{}</a></li>\n", e.href, esc(&data.labels.cover)),
        );
    }
    if let Some(e) = entries.iter().find(|e| e.landmark == Some("bodymatter")) {
        landmarks.push_str(&format!(
            "<li><a epub:type=\"bodymatter\" href=\"{}\">{}</a></li>\n",
            e.href,
            esc(&data.labels.start)
        ));
    }
    let body = format!(
        "<nav epub:type=\"toc\" role=\"doc-toc\" id=\"toc\">\n<h1 class=\"toc-title\">{}</h1>\n<ol class=\"toc\">\n{toc}</ol>\n</nav>\n\
         <nav epub:type=\"landmarks\" id=\"landmarks\" hidden=\"hidden\">\n<ol>\n{landmarks}</ol>\n</nav>\n",
        esc(&data.labels.contents)
    );
    xhtml(data, &data.labels.contents, "frontmatter", &body, "css/style.css")
}

fn ncx(data: &RenderData, entries: &[Entry]) -> String {
    fn walk(nodes: &[TocNode], n: &mut usize, out: &mut String) {
        for node in nodes {
            *n += 1;
            out.push_str(&format!(
                "<navPoint id=\"np{n}\" playOrder=\"{n}\"><navLabel><text>{}</text></navLabel><content src=\"{}\"/>",
                esc(&node.entry.title),
                node.entry.href,
            ));
            if !node.children.is_empty() {
                out.push('\n');
                walk(&node.children, n, out);
            }
            out.push_str("</navPoint>\n");
        }
    }
    let tree = toc_tree(entries);
    let depth = tree.iter().map(TocNode::levels).max().unwrap_or(1);
    let mut points = String::new();
    walk(&tree, &mut 0, &mut points);
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <ncx xmlns=\"http://www.daisy.org/z3986/2005/ncx/\" version=\"2005-1\" xml:lang=\"{}\">\n\
         <head><meta name=\"dtb:uid\" content=\"{}\"/><meta name=\"dtb:depth\" content=\"{depth}\"/>\
         <meta name=\"dtb:totalPageCount\" content=\"0\"/><meta name=\"dtb:maxPageNumber\" content=\"0\"/></head>\n\
         <docTitle><text>{}</text></docTitle>\n<navMap>\n{points}</navMap>\n</ncx>\n",
        esc(&data.meta.language_tag),
        esc(&data.meta.identifier),
        esc(&data.meta.title)
    )
}

/// Image de couverture intégrée à l'EPUB : chemin dans le paquet et type.
struct CoverImage {
    href: String,
    media_type: &'static str,
}

fn opf(data: &RenderData, entries: &[Entry], nav_in_spine_after: Option<usize>, cover: Option<&CoverImage>) -> String {
    let m = &data.meta;
    let mut meta = String::new();
    meta.push_str(&format!("<dc:identifier id=\"bookid\">{}</dc:identifier>\n", esc(&m.identifier)));
    if let Some(isbn) = &m.isbn {
        let digits: String = isbn.chars().filter(|c| c.is_ascii_digit() || *c == 'X').collect();
        meta.push_str(&format!("<dc:identifier id=\"isbn\">urn:isbn:{digits}</dc:identifier>\n"));
    }
    meta.push_str(&format!("<dc:title>{}</dc:title>\n", esc(&m.title)));
    if !m.author.is_empty() {
        meta.push_str(&format!("<dc:creator id=\"creator\">{}</dc:creator>\n", esc(&m.author)));
    }
    meta.push_str(&format!("<dc:language>{}</dc:language>\n", esc(&m.language_tag)));
    if let Some(p) = &m.publisher {
        meta.push_str(&format!("<dc:publisher>{}</dc:publisher>\n", esc(p)));
    }
    meta.push_str(&format!("<dc:date>{}</dc:date>\n", m.year));
    if let Some(d) = &m.description {
        meta.push_str(&format!("<dc:description>{}</dc:description>\n", esc(d)));
    }
    meta.push_str(&format!(
        "<meta property=\"dcterms:modified\">{}</meta>\n",
        chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ")
    ));
    if cover.is_some() {
        meta.push_str("<meta name=\"cover\" content=\"cover-image\"/>\n");
    }
    let illustrated = !data.images.is_empty();
    if cover.is_some() || illustrated {
        meta.push_str("<meta property=\"schema:accessMode\">visual</meta>\n");
    }
    if illustrated && data.images_described {
        meta.push_str("<meta property=\"schema:accessibilityFeature\">alternativeText</meta>\n");
    }
    // Accessibilité (schema.org), exigée par l'Acte européen sur l'accessibilité.
    for (prop, value) in [
        ("schema:accessMode", "textual"),
        // Sans description, une image ne passe pas par le seul texte.
        ("schema:accessModeSufficient", if data.images_described { "textual" } else { "textual,visual" }),
        ("schema:accessibilityFeature", "structuralNavigation"),
        ("schema:accessibilityFeature", "tableOfContents"),
        ("schema:accessibilityFeature", "readingOrder"),
        ("schema:accessibilityHazard", "none"),
        ("schema:accessibilitySummary", &esc(&data.labels.accessibility)),
    ] {
        meta.push_str(&format!("<meta property=\"{prop}\">{value}</meta>\n"));
    }
    meta.push_str(&format!("<meta name=\"generator\" content=\"Manuce {}\"/>\n", env!("CARGO_PKG_VERSION")));

    let mut manifest = String::from(
        "<item id=\"nav\" href=\"nav.xhtml\" media-type=\"application/xhtml+xml\" properties=\"nav\"/>\n\
         <item id=\"ncx\" href=\"toc.ncx\" media-type=\"application/x-dtbncx+xml\"/>\n\
         <item id=\"css\" href=\"css/style.css\" media-type=\"text/css\"/>\n",
    );
    if let Some(c) = cover {
        manifest.push_str(&format!(
            "<item id=\"cover-image\" href=\"{}\" media-type=\"{}\" properties=\"cover-image\"/>\n",
            c.href, c.media_type
        ));
    }
    for (i, image) in data.images.iter().enumerate() {
        manifest.push_str(&format!(
            "<item id=\"img-{:03}\" href=\"{}\" media-type=\"{}\"/>\n",
            i + 1,
            image.name,
            image.info.format.media_type()
        ));
    }
    let mut spine = String::new();
    for (i, e) in entries.iter().enumerate() {
        manifest
            .push_str(&format!("<item id=\"{}\" href=\"{}\" media-type=\"application/xhtml+xml\"/>\n", e.id, e.href));
        spine.push_str(&format!("<itemref idref=\"{}\"/>\n", e.id));
        if nav_in_spine_after == Some(i) {
            spine.push_str("<itemref idref=\"nav\"/>\n");
        }
    }
    if nav_in_spine_after == Some(usize::MAX) {
        spine.insert_str(0, "<itemref idref=\"nav\"/>\n");
    }

    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <package xmlns=\"http://www.idpf.org/2007/opf\" version=\"3.0\" unique-identifier=\"bookid\" xml:lang=\"{}\">\n\
         <metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\n{meta}</metadata>\n\
         <manifest>\n{manifest}</manifest>\n<spine toc=\"ncx\">\n{spine}</spine>\n</package>\n",
        esc(&m.language_tag)
    )
}

const CONTAINER: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
<container version=\"1.0\" xmlns=\"urn:oasis:names:tc:opendocument:xmlns:container\">\n\
<rootfiles><rootfile full-path=\"OEBPS/content.opf\" media-type=\"application/oebps-package+xml\"/></rootfiles>\n\
</container>\n";

/// Produit le fichier EPUB complet.
/// EPUB générique (liens boutique : adresse par défaut).
pub fn export_epub(book: &Book) -> Result<Vec<u8>, Error> {
    export_epub_for(book, None)
}

/// EPUB destiné à une boutique : ses liens boutique pointent vers elle.
pub fn export_epub_for(book: &Book, store: Option<Store>) -> Result<Vec<u8>, Error> {
    let data = prepare_for(book, Target::Ebook, store)?;
    data.require_images()?;
    let theme = themes::get(&book.settings.theme)?;

    // Image de couverture (ignorée si elle est introuvable : le contrôle avant publication le signale).
    let cover_image =
        book.cover.front_image.as_deref().filter(|p| !p.is_empty()).and_then(|p| crate::images::load_image(p).ok());
    let cover_ref = cover_image.as_ref().map(|(_, info)| CoverImage {
        href: format!("images/cover.{}", info.format.extension()),
        media_type: info.format.media_type(),
    });

    // Fichiers de contenu, dans l'ordre de lecture.
    let mut files: Vec<(Entry, String)> = Vec::new();
    if let Some(c) = &cover_ref {
        let alt = format!("{} : {}", data.labels.cover, data.meta.title);
        let body = format!(
            "<section class=\"cover\" epub:type=\"cover\">\n<img src=\"../{}\" alt=\"{}\"/>\n</section>\n",
            c.href,
            esc(&alt)
        );
        files.push((
            Entry {
                id: "cover".into(),
                href: "text/cover.xhtml".into(),
                title: data.labels.cover.clone(),
                in_toc: false,
                depth: 0,
                landmark: Some("cover"),
            },
            xhtml(&data, &data.labels.cover, "cover", &body, "../css/style.css"),
        ));
    }
    if data.pages.title_page {
        files.push((
            Entry {
                id: "titlepage".into(),
                href: "text/titlepage.xhtml".into(),
                title: data.meta.title.clone(),
                in_toc: false,
                depth: 0,
                landmark: None,
            },
            xhtml(&data, &data.meta.title, "frontmatter", &title_page(&data), "../css/style.css"),
        ));
    }
    if data.pages.copyright_page {
        files.push((
            Entry {
                id: "copyright".into(),
                href: "text/copyright.xhtml".into(),
                title: "Copyright".into(),
                in_toc: false,
                depth: 0,
                landmark: None,
            },
            xhtml(&data, "Copyright", "frontmatter", &copyright_page(&data), "../css/style.css"),
        ));
    }
    for ch in &data.lead {
        let title = ch.toc_title().unwrap_or(&data.meta.title).to_string();
        let html = xhtml(&data, &title, "frontmatter", &chapter_section(ch, &data), "../css/style.css");
        files.push((
            Entry {
                id: ch.id.clone(),
                href: format!("text/{}.xhtml", ch.id),
                title,
                in_toc: ch.toc,
                depth: 0,
                landmark: None,
            },
            html,
        ));
    }
    // La table des matières visible se place après la dédicace.
    let nav_after = if data.pages.toc { files.len().checked_sub(1).or(Some(usize::MAX)) } else { None };
    let mut body_marked = false;
    for ch in &data.chapters {
        let (body_type, _) = semantics(ch.kind);
        let title = ch.nav_title(&data.meta.lang).unwrap_or_else(|| data.meta.title.clone());
        let html = xhtml(&data, &title, body_type, &chapter_section(ch, &data), "../css/style.css");
        let landmark =
            if !body_marked && matches!(ch.kind, ChapterKind::Chapter | ChapterKind::Part | ChapterKind::Volume) {
                body_marked = true;
                Some("bodymatter")
            } else {
                None
            };
        files.push((
            Entry {
                id: ch.id.clone(),
                href: format!("text/{}.xhtml", ch.id),
                title,
                in_toc: ch.toc,
                depth: ch.depth,
                landmark,
            },
            html,
        ));
    }

    let entries: Vec<Entry> = files
        .iter()
        .map(|(e, _)| Entry {
            id: e.id.clone(),
            href: e.href.clone(),
            title: e.title.clone(),
            in_toc: e.in_toc,
            depth: e.depth,
            landmark: e.landmark,
        })
        .collect();

    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    // Le fichier « mimetype » doit être le premier, non compressé.
    zip.start_file("mimetype", stored)?;
    zip.write_all(b"application/epub+zip")?;
    zip.start_file("META-INF/container.xml", deflated)?;
    zip.write_all(CONTAINER.as_bytes())?;
    zip.start_file("OEBPS/content.opf", deflated)?;
    zip.write_all(opf(&data, &entries, nav_after, cover_ref.as_ref()).as_bytes())?;
    zip.start_file("OEBPS/nav.xhtml", deflated)?;
    zip.write_all(nav_document(&data, &entries).as_bytes())?;
    zip.start_file("OEBPS/toc.ncx", deflated)?;
    zip.write_all(ncx(&data, &entries).as_bytes())?;
    zip.start_file("OEBPS/css/style.css", deflated)?;
    zip.write_all(theme.full_css().as_bytes())?;
    for (entry, html) in &files {
        zip.start_file(format!("OEBPS/{}", entry.href), deflated)?;
        zip.write_all(html.as_bytes())?;
    }
    if let (Some((bytes, _)), Some(c)) = (&cover_image, &cover_ref) {
        // Une image JPEG ou PNG est déjà compressée.
        zip.start_file(format!("OEBPS/{}", c.href), stored)?;
        zip.write_all(bytes)?;
    }
    for image in &data.images {
        zip.start_file(format!("OEBPS/{}", image.name), stored)?;
        zip.write_all(&image.data)?;
    }
    Ok(zip.finish()?.into_inner())
}

/// Page HTML autonome montrant un chapitre tel qu'il apparaîtra sur une
/// liseuse (utilisée par l'aperçu de l'application).
pub fn preview_chapter_html(book: &Book, index: usize) -> Result<String, Error> {
    let data = prepare(book, Target::Ebook)?;
    let theme = themes::get(&book.settings.theme)?;
    let all: Vec<&RenderChapter> = data.lead.iter().chain(data.chapters.iter()).collect();
    let mut section = match all.get(index) {
        Some(ch) => chapter_section(ch, &data),
        None => title_page(&data),
    };
    // La page est autonome : ses images sont écrites dedans.
    for image in &data.images {
        let src = format!("src=\"../{}\"", image.name);
        if section.contains(&src) {
            section =
                section.replace(&src, &format!("src=\"{}\"", crate::images::data_url(&image.data, image.info.format)));
        }
    }
    Ok(format!(
        "<!DOCTYPE html><html lang=\"{}\"><head><meta charset=\"utf-8\"><style>{}\n\
         html {{ background: #fbf8f1; }} body {{ max-width: 34em; margin: 2em auto; padding: 0 1.2em; \
         font-family: Georgia, 'Libertinus Serif', serif; color: #1d1b16; }}</style></head><body>{}</body></html>",
        esc(&data.meta.language_tag),
        theme.full_css(),
        section
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::markdown::import_markdown;
    use std::io::Read;

    #[test]
    fn epub_structure() {
        let book = import_markdown(
            "---\ntitre: Essai\nauteur: A. B.\n---\n# Dédicace\n\nÀ toi.\n\n# Chapitre 1 : Un\n\n\"Salut\" & bienvenue.\n\n***\n\nSuite.\n",
        )
        .unwrap();
        let bytes = export_epub(&book).unwrap();
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        assert_eq!(zip.by_index(0).unwrap().name().unwrap(), "mimetype");
        let mut opf = String::new();
        zip.by_name("OEBPS/content.opf").unwrap().read_to_string(&mut opf).unwrap();
        assert!(opf.contains("<dc:title>Essai</dc:title>"));
        let mut ch = String::new();
        zip.by_name("OEBPS/text/ch-002.xhtml").unwrap().read_to_string(&mut ch).unwrap();
        assert!(ch.contains("«\u{a0}Salut\u{a0}» &amp; bienvenue."), "{ch}");
        assert!(ch.contains("class=\"scene-break\""));
        // Les documents XHTML doivent être du XML bien formé.
        roxmltree::Document::parse_with_options(
            &ch,
            roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() },
        )
        .unwrap();
    }

    #[test]
    fn drop_cap_and_ornaments() {
        let mut book =
            import_markdown("# Un\n\nÉté comme hiver.\n\n***\n\nSuite.\n\n# Deux\n\n« Bonjour », dit-il.\n").unwrap();
        book.settings.drop_cap = crate::model::DropCap::ThreeLines;
        book.settings.scene_break = crate::model::SceneBreakStyle::Fleuron;
        let data = prepare(&book, Target::Ebook).unwrap();
        let first = chapter_section(&data.chapters[0], &data);
        assert!(
            first.contains(
                "<p class=\"first dropcap-3\"><span class=\"dropcap\">É</span><span class=\"lead\">té</span>"
            ),
            "{first}"
        );
        assert!(first.contains("scene-break scene-ornament"), "{first}");
        assert!(first.contains("\u{2767}"));
        // Un chapitre qui commence par un guillemet n'a pas de lettrine.
        assert!(!data.chapters[1].drop_cap);
        assert!(!chapter_section(&data.chapters[1], &data).contains("dropcap"));
    }

    #[test]
    fn links_and_store_links() {
        use crate::model::{Link, StoreLink};
        let mut book = import_markdown("# Un\n\nVoir [mon site](https://exemple.fr) et le tome 2.\n").unwrap();
        // « tome 2 » devient un lien boutique.
        let inlines = book.chapters[0].blocks[0].inlines_mut().unwrap();
        let Inline::Text { text, .. } = inlines.last_mut().unwrap() else { panic!() };
        *text = " et le ".into();
        inlines.push(Inline::text("tome 2"));
        if let Some(Inline::Text { link, .. }) = inlines.last_mut() {
            *link = Some(Link::Store { store: "t2".into() });
        }
        inlines.push(Inline::text("."));
        let mut store_link = StoreLink { id: "t2".into(), name: "Tome 2".into(), ..Default::default() };
        store_link.urls.insert(Store::Amazon, "https://amazon.fr/t2".into());
        store_link.urls.insert(Store::Kobo, "https://kobo.com/t2".into());
        book.store_links.push(store_link);

        let html = |store| {
            let data = prepare_for(&book, Target::Ebook, store).unwrap();
            chapter_section(&data.chapters[0], &data)
        };
        let kobo = html(Some(Store::Kobo));
        assert!(kobo.contains("<a href=\"https://exemple.fr\">mon site</a>"), "{kobo}");
        assert!(
            kobo.contains("<a href=\"https://kobo.com/t2\">tome\u{a0}2</a>")
                || kobo.contains("<a href=\"https://kobo.com/t2\">tome 2</a>"),
            "{kobo}"
        );
        assert!(html(Some(Store::Amazon)).contains("https://amazon.fr/t2"));
        // Pas d'adresse pour Apple ni d'adresse par défaut : le texte reste, sans lien.
        let apple = html(Some(Store::Apple));
        assert!(!apple.contains("amazon") && !apple.contains("kobo") && apple.contains("tome"));
        // Sur papier, aucun lien.
        let print = super::super::prepare::prepare(&book, Target::Print).unwrap();
        assert!(
            print.chapters[0].blocks[0]
                .inlines()
                .unwrap()
                .iter()
                .all(|i| !matches!(i, Inline::Text { link: Some(_), .. }))
        );
    }

    #[test]
    fn footnotes_in_epub() {
        let book = import_markdown("# Un\n\nIl partit[^1] \"vite\".\n\n[^1]: Vers le \"nord\".\n").unwrap();
        let data = prepare(&book, Target::Ebook).unwrap();
        let html = chapter_section(&data.chapters[0], &data);
        assert!(html.contains("epub:type=\"noteref\""), "{html}");
        assert!(html.contains("<aside class=\"footnote\" epub:type=\"footnote\""), "{html}");
        // La typographie s'applique aussi au texte des notes.
        assert!(html.contains("«\u{a0}nord\u{a0}»"), "{html}");
        let bytes = export_epub(&book).unwrap();
        assert!(!bytes.is_empty());
    }
}
