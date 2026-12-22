//! Import des manuscrits Markdown (.md) et texte brut (.txt).
//!
//! Conventions :
//! - `# Titre` commence un chapitre (ou `##` si un seul `#` sert de titre au livre) ;
//! - `---`, `***` ou `* * *` seuls sur une ligne marquent un changement de scène ;
//! - `*italique*`, `**gras**`, `> citation` ;
//! - `![description](carte.png "légende")` place une image ;
//! - un en-tête YAML facultatif donne les métadonnées :
//!
//! ```text
//! ---
//! titre: Le Chant des marées
//! auteur: Camille Martin
//! langue: fr
//! ---
//! ```

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

use super::structure::{RawKind, RawPara, build_book, clean_inlines, fold};
use crate::Error;
use crate::model::{Book, Inline, Link, Metadata, Picture, plain_text};

/// Sépare l'en-tête YAML (s'il existe) du reste du texte.
fn split_front_matter(text: &str) -> (Option<&str>, &str) {
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let Some(rest) = text.strip_prefix("---\n").or_else(|| text.strip_prefix("---\r\n")) else {
        return (None, text);
    };
    let mut offset = 0;
    for line in rest.split_inclusive('\n') {
        if line.trim_end() == "---" || line.trim_end() == "..." {
            return (Some(&rest[..offset]), &rest[offset + line.len()..]);
        }
        offset += line.len();
    }
    (None, text)
}

fn apply_front_matter(yaml: &str, meta: &mut Metadata) {
    for line in yaml.lines() {
        let Some((key, value)) = line.split_once(':') else { continue };
        let value = value.trim().trim_matches(|c| c == '"' || c == '\'').trim().to_string();
        if value.is_empty() {
            continue;
        }
        match fold(key.trim()).as_str() {
            "title" | "titre" => meta.title = value,
            "subtitle" | "sous-titre" | "soustitre" => meta.subtitle = Some(value),
            "author" | "auteur" | "autrice" | "auteure" => meta.author = value,
            "lang" | "language" | "langue" => meta.language = value,
            "publisher" | "editeur" | "editions" | "maison" => meta.publisher = Some(value),
            "year" | "annee" => meta.year = value.parse().ok(),
            "isbn" | "isbn_print" | "isbn-papier" | "isbn_papier" => meta.isbn_print = Some(value),
            "isbn_ebook" | "isbn-numerique" | "isbn_numerique" => meta.isbn_ebook = Some(value),
            "description" | "resume" => meta.description = Some(value),
            _ => {}
        }
    }
}

/// Décode les `%20` d'une adresse (« ma%20carte.png » désigne « ma carte.png »).
fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let code =
            (bytes[i] == b'%').then(|| s.get(i + 1..i + 3)).flatten().and_then(|hex| u8::from_str_radix(hex, 16).ok());
        out.push(code.unwrap_or(bytes[i]));
        i += if code.is_some() { 3 } else { 1 };
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}

/// Importe un texte Markdown.
pub fn import_markdown(text: &str) -> Result<Book, Error> {
    let (front, body) = split_front_matter(text);
    let mut metadata = Metadata::default();
    if let Some(yaml) = front {
        apply_front_matter(yaml, &mut metadata);
    }

    let mut paras: Vec<RawPara> = Vec::new();
    let mut current: Option<RawPara> = None;
    let mut italic = 0u32;
    let mut bold = 0u32;
    let mut quote_depth = 0u32;
    let mut link: Option<Link> = None;
    let text = |t: &str, italic: u32, bold: u32, link: &Option<Link>| {
        let mut inline = Inline::styled(t, italic > 0, bold > 0, false);
        if let Inline::Text { link: l, .. } = &mut inline {
            l.clone_from(link);
        }
        inline
    };

    let flush = |current: &mut Option<RawPara>, paras: &mut Vec<RawPara>| {
        if let Some(p) = current.take() {
            paras.push(p);
        }
    };

    // Notes : `texte[^1]` et, n'importe où, `[^1]: la note`. Les appels sont
    // posés en attente et remplis à la fin, quand toutes les notes sont lues.
    let mut note: Option<String> = None;
    let mut notes: std::collections::HashMap<String, Vec<Inline>> = std::collections::HashMap::new();
    const PENDING: char = '\u{0}';
    // Image en cours : le texte qu'elle contient est sa description.
    let mut image: Option<(Picture, String)> = None;
    // Images du paragraphe en cours, à placer après lui.
    let mut waiting: Vec<Picture> = Vec::new();

    for event in Parser::new_ext(body, Options::ENABLE_FOOTNOTES) {
        // Dans une définition de note, le texte va à la note.
        if let Some(label) = &note {
            let target = notes.entry(label.clone()).or_default();
            match event {
                Event::End(TagEnd::FootnoteDefinition) => note = None,
                Event::Start(Tag::Paragraph) if !target.is_empty() => target.push(Inline::Break),
                Event::Start(Tag::Emphasis) => italic += 1,
                Event::End(TagEnd::Emphasis) => italic = italic.saturating_sub(1),
                Event::Start(Tag::Strong) => bold += 1,
                Event::End(TagEnd::Strong) => bold = bold.saturating_sub(1),
                Event::Start(Tag::Link { dest_url, .. }) => {
                    let url = dest_url.trim();
                    let lower = url.to_lowercase();
                    link =
                        (lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:"))
                            .then(|| Link::Url(url.to_string()));
                }
                Event::End(TagEnd::Link) => link = None,
                Event::Text(t) | Event::Code(t) => target.push(text(t.as_ref(), italic, bold, &link)),
                Event::SoftBreak => target.push(text(" ", italic, bold, &link)),
                Event::HardBreak => target.push(Inline::Break),
                _ => {}
            }
            continue;
        }
        if let Some((_, alt)) = image.as_mut() {
            match event {
                Event::Text(t) | Event::Code(t) => alt.push_str(&t),
                Event::SoftBreak | Event::HardBreak => alt.push(' '),
                Event::End(TagEnd::Image) => {
                    let (mut picture, alt) = image.take().expect("image en cours");
                    picture.alt = Some(alt.trim().to_string()).filter(|a| !a.is_empty());
                    let started = current.as_ref().is_some_and(|p| !plain_text(&p.inlines).trim().is_empty());
                    if started { waiting.push(picture) } else { paras.push(RawPara::image(picture)) }
                }
                _ => {}
            }
            continue;
        }
        match event {
            Event::Start(Tag::Image { dest_url, title, .. }) => {
                let mut picture = Picture::new(percent_decode(dest_url.trim()));
                picture.caption = Some(title.trim().to_string()).filter(|c| !c.is_empty());
                image = Some((picture, String::new()));
            }
            Event::Start(Tag::FootnoteDefinition(label)) => {
                flush(&mut current, &mut paras);
                note = Some(label.to_string());
            }
            Event::FootnoteReference(label) => {
                let p = current.get_or_insert_with(|| RawPara::new(RawKind::Normal, Vec::new()));
                p.inlines.push(Inline::Note { inlines: vec![Inline::text(format!("{PENDING}{label}"))] });
            }
            Event::Start(Tag::Heading { level, .. }) => {
                flush(&mut current, &mut paras);
                current = Some(RawPara::new(RawKind::Heading(level as u8), Vec::new()));
            }
            Event::Start(Tag::Paragraph) => {
                flush(&mut current, &mut paras);
                let kind = if quote_depth > 0 { RawKind::Quote } else { RawKind::Normal };
                current = Some(RawPara::new(kind, Vec::new()));
            }
            Event::Start(Tag::Item) => {
                flush(&mut current, &mut paras);
                current = Some(RawPara::new(RawKind::Normal, Vec::new()));
            }
            Event::End(TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::Item) => {
                flush(&mut current, &mut paras);
                paras.extend(waiting.drain(..).map(RawPara::image));
            }
            Event::Start(Tag::BlockQuote(_)) => quote_depth += 1,
            Event::End(TagEnd::BlockQuote(_)) => quote_depth = quote_depth.saturating_sub(1),
            Event::Start(Tag::Emphasis) => italic += 1,
            Event::End(TagEnd::Emphasis) => italic = italic.saturating_sub(1),
            Event::Start(Tag::Strong) => bold += 1,
            Event::End(TagEnd::Strong) => bold = bold.saturating_sub(1),
            Event::Start(Tag::Link { dest_url, .. }) => {
                let url = dest_url.trim();
                let lower = url.to_lowercase();
                link = (lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("mailto:"))
                    .then(|| Link::Url(url.to_string()));
            }
            Event::End(TagEnd::Link) => link = None,
            Event::Text(t) | Event::Code(t) => {
                let p = current.get_or_insert_with(|| RawPara::new(RawKind::Normal, Vec::new()));
                p.inlines.push(text(t.as_ref(), italic, bold, &link));
            }
            Event::SoftBreak => {
                if let Some(p) = current.as_mut() {
                    p.inlines.push(text(" ", italic, bold, &link));
                }
            }
            Event::HardBreak => {
                if let Some(p) = current.as_mut() {
                    p.inlines.push(Inline::Break);
                }
            }
            Event::Rule => {
                flush(&mut current, &mut paras);
                paras.push(RawPara::scene_break());
            }
            _ => {}
        }
    }
    flush(&mut current, &mut paras);
    // Chaque appel reçoit le texte de sa note (un appel sans note disparaît).
    for p in paras.iter_mut() {
        p.inlines = std::mem::take(&mut p.inlines)
            .into_iter()
            .filter_map(|inline| match &inline {
                Inline::Note { inlines } => match inlines.as_slice() {
                    [Inline::Text { text, .. }] if text.starts_with(PENDING) => {
                        notes.get(&text[1..]).map(|n| Inline::Note { inlines: clean_inlines(n.clone()) })
                    }
                    _ => Some(inline),
                },
                _ => Some(inline),
            })
            .collect();
    }
    Ok(build_book(paras, metadata))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Block;

    #[test]
    fn markdown_with_front_matter() {
        let md = "---\ntitre: Le Chant des marées\nauteur: Camille Martin\nlangue: fr\n---\n\n\
                  # Chapitre 1 : L'arrivée\n\nIl *pleuvait* sur le port.\nLe vent soufflait.\n\n* * *\n\n\
                  Le lendemain.\n\n> Une citation.\n\n# Remerciements\n\nMerci.\n";
        let book = import_markdown(md).unwrap();
        assert_eq!(book.metadata.title, "Le Chant des marées");
        assert_eq!(book.metadata.author, "Camille Martin");
        assert_eq!(book.chapters.len(), 2);
        let ch = &book.chapters[0];
        assert_eq!(ch.title.as_deref(), Some("L'arrivée"));
        assert_eq!(
            ch.blocks[0],
            Block::Paragraph {
                inlines: vec![
                    Inline::text("Il "),
                    Inline::italic("pleuvait"),
                    Inline::text(" sur le port. Le vent soufflait.")
                ],
                align: Default::default()
            }
        );
        assert_eq!(ch.blocks[1], Block::SceneBreak);
        assert!(matches!(ch.blocks[3], Block::Quote { .. }));
        assert_eq!(book.chapters[1].kind, crate::model::ChapterKind::Acknowledgments);
    }

    #[test]
    fn plain_text_without_headings() {
        let book = import_markdown("Chapitre 1\n\nUn.\n\nChapitre 2\n\nDeux.\n").unwrap();
        assert_eq!(book.chapters.len(), 2);
        assert!(book.chapters.iter().all(|c| c.numbered && c.title.is_none()));
    }

    #[test]
    fn footnotes() {
        let md =
            "# Un\n\nIl partit[^a] au matin[^b].\n\n[^a]: Vers le *nord*.\n\n    Seconde ligne.\n\n[^b]: Très tôt.\n";
        let book = import_markdown(md).unwrap();
        assert_eq!(book.chapters.len(), 1);
        assert_eq!(book.chapters[0].blocks.len(), 1, "les définitions ne sont pas des paragraphes");
        let inlines = book.chapters[0].blocks[0].inlines().unwrap();
        let notes: Vec<String> = inlines
            .iter()
            .filter_map(|i| match i {
                Inline::Note { inlines } => Some(crate::model::plain_text(inlines)),
                _ => None,
            })
            .collect();
        assert_eq!(notes, vec!["Vers le nord.\nSeconde ligne.".to_string(), "Très tôt.".to_string()]);
        assert!(
            matches!(&inlines[1], Inline::Note { inlines } if matches!(&inlines[1], Inline::Text { italic: true, .. }))
        );
    }
}
