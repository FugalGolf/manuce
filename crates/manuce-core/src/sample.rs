//! L'extrait gratuit : les premiers chapitres du livre, suivis d'une page qui
//! dit où trouver la suite.
//!
//! C'est un livre comme un autre ([`Book`]), que l'on exporte ensuite en EPUB
//! ou en PDF : il garde le thème, la couverture et les réglages de l'original.

use crate::Error;
use crate::model::{Align, Block, Book, Chapter, ChapterKind, Inline, Link, primary_language};

/// Nombre de chapitres (prologue et épilogue compris) qui ont du texte.
pub fn chapter_count(book: &Book) -> usize {
    book.chapters.iter().filter(|c| is_counted(c)).count()
}

fn is_counted(ch: &Chapter) -> bool {
    ch.kind == ChapterKind::Chapter && ch.blocks.iter().any(|b| !b.plain_text().trim().is_empty())
}

struct Texts {
    /// Mention ajoutée au titre du livre.
    mention: &'static str,
    heading: &'static str,
    /// Phrase qui présente l'adresse, et phrase sans adresse.
    with_link: &'static str,
    without_link: &'static str,
}

fn texts(lang: &str) -> Texts {
    let t = |mention, heading, with_link, without_link| Texts { mention, heading, with_link, without_link };
    match primary_language(lang).as_str() {
        "en" => t(
            "free sample",
            "To be continued…",
            "This sample ends here. Read the rest of the book at:",
            "This sample ends here. The full book is available from your favorite bookstore.",
        ),
        "de" => t(
            "Leseprobe",
            "Fortsetzung folgt…",
            "Hier endet die Leseprobe. Das ganze Buch finden Sie hier:",
            "Hier endet die Leseprobe. Das ganze Buch ist im Buchhandel erhältlich.",
        ),
        "es" => t(
            "muestra gratuita",
            "Continuará…",
            "Aquí termina la muestra. Encuentre el libro completo en:",
            "Aquí termina la muestra. El libro completo está disponible en su librería.",
        ),
        "it" => t(
            "estratto gratuito",
            "Continua…",
            "L'estratto finisce qui. Il libro completo è disponibile su:",
            "L'estratto finisce qui. Il libro completo è disponibile in libreria.",
        ),
        _ => t(
            "extrait gratuit",
            "À suivre…",
            "Cet extrait s'arrête ici. Retrouvez la suite du livre sur :",
            "Cet extrait s'arrête ici. Le livre complet est disponible chez votre libraire.",
        ),
    }
}

/// Un identifiant propre à une édition dérivée (extrait, gros caractères), mais
/// toujours le même pour un livre donné : une nouvelle version remplace
/// l'ancienne dans les liseuses.
pub(crate) fn derived_identifier(identifier: &str, mask: u8, suffix: &str) -> String {
    let uuid = identifier.strip_prefix("urn:uuid:").and_then(|s| uuid::Uuid::parse_str(s).ok());
    match uuid {
        Some(uuid) => {
            let mut bytes = *uuid.as_bytes();
            bytes[15] ^= mask;
            format!("urn:uuid:{}", uuid::Uuid::from_bytes(bytes))
        }
        None => format!("{identifier}-{suffix}"),
    }
}

/// L'extrait : tout ce qui précède, puis les `chapters` premiers chapitres,
/// une page « À suivre » (avec l'adresse `url` si elle est donnée), et les
/// pages « à propos de l'auteur » et « du même auteur » du livre.
pub fn sample_book(book: &Book, chapters: usize, url: Option<&str>) -> Result<Book, Error> {
    let total = chapter_count(book);
    if chapters == 0 || chapters >= total {
        return Err(Error::Sample(crate::tr!(
            "choisissez moins de chapitres que n'en compte le livre ({total})",
            total = total
        )));
    }
    let mut left = chapters;
    let end = book
        .chapters
        .iter()
        .position(|ch| {
            left -= usize::from(is_counted(ch));
            left == 0
        })
        .map_or(book.chapters.len(), |i| i + 1);

    let t = texts(&book.metadata.language);
    let centered = |inlines| Block::Paragraph { inlines, align: Align::Center };
    let mut blocks = Vec::new();
    match url.map(str::trim).filter(|u| !u.is_empty()) {
        Some(url) => {
            // Sans « https:// », l'adresse se lit mieux et se recopie depuis le papier.
            let shown = url.trim_start_matches("https://").trim_start_matches("http://").trim_end_matches('/');
            let mut address = Inline::text(shown);
            if let Inline::Text { link, .. } = &mut address {
                *link = Some(Link::Url(if url.contains(':') { url.to_string() } else { format!("https://{url}") }));
            }
            blocks.push(centered(vec![Inline::text(t.with_link)]));
            blocks.push(centered(vec![address]));
        }
        None => blocks.push(centered(vec![Inline::text(t.without_link)])),
    }

    let mut out = book.clone();
    out.chapters.truncate(end);
    let mut id = "suite".to_string();
    while book.chapters.iter().any(|c| c.id == id) {
        id.push('x');
    }
    out.chapters.push(Chapter {
        id,
        kind: ChapterKind::Afterword,
        title: Some(t.heading.into()),
        subtitle: None,
        numbered: false,
        blocks,
        origin: None,
    });
    out.chapters.extend(
        book.chapters[end..]
            .iter()
            .filter(|c| matches!(c.kind, ChapterKind::AboutAuthor | ChapterKind::AlsoBy))
            .cloned(),
    );

    let m = &mut out.metadata;
    m.title = format!("{} ({})", m.title.trim(), t.mention);
    m.identifier = derived_identifier(&m.identifier, 0xFF, "extrait");
    // L'ISBN est celui du livre complet.
    m.isbn_ebook = None;
    m.isbn_print = None;
    out.source = None;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::epub::export_epub;
    use crate::import::markdown::import_markdown;

    fn book() -> Book {
        import_markdown(
            "---\ntitre: Essai\nauteur: A. B.\n---\n# Dédicace\n\nÀ toi.\n\n# Partie 1\n\n# Prologue\n\nAvant.\n\n\
             # Chapitre 1\n\nUn.\n\n# Partie 2\n\n# Chapitre 2\n\nDeux.\n\n# Remerciements\n\nMerci.\n\n\
             # À propos de l'auteur\n\nA. B. écrit.\n",
        )
        .unwrap()
    }

    #[test]
    fn keeps_the_first_chapters() {
        let mut book = book();
        book.metadata.isbn_ebook = Some("978-2-0000-0000-0".into());
        assert_eq!(chapter_count(&book), 3);
        let sample = sample_book(&book, 2, Some("https://exemple.fr/essai/")).unwrap();
        let kinds: Vec<_> = sample.chapters.iter().map(|c| c.kind).collect();
        use ChapterKind::*;
        // Ni la deuxième partie, ni les remerciements.
        assert_eq!(kinds, vec![Dedication, Part, Chapter, Chapter, Afterword, AboutAuthor]);
        assert_eq!(sample.metadata.title, "Essai (extrait gratuit)");
        assert_eq!(sample.metadata.isbn_ebook, None);
        let end = &sample.chapters[4].blocks;
        assert_eq!(end[1].plain_text(), "exemple.fr/essai");
        assert!(matches!(
            &end[1].inlines().unwrap()[0],
            Inline::Text { link: Some(Link::Url(u)), .. } if u == "https://exemple.fr/essai/"
        ));
        // Identifiant distinct du livre, mais stable d'un export à l'autre.
        let again = sample_book(&book, 1, None).unwrap();
        assert_ne!(sample.metadata.identifier, book.metadata.identifier);
        assert_eq!(sample.metadata.identifier, again.metadata.identifier);
        assert!(!export_epub(&sample).unwrap().is_empty());
    }

    #[test]
    fn refuses_the_whole_book() {
        assert!(sample_book(&book(), 0, None).is_err());
        assert!(sample_book(&book(), 3, None).is_err());
    }
}
