//! L'édition en gros caractères : le même livre, composé pour les lecteurs
//! malvoyants et vendu à part.
//!
//! Comme l'extrait gratuit, c'est un livre dérivé de l'original ([`Book`]),
//! que l'on passe ensuite aux exports habituels. Le texte est en 16 points au
//! moins (le seuil d'Amazon KDP), plus espacé, aligné à gauche et sans césure :
//! des espaces réguliers et des mots entiers se lisent mieux.

use crate::model::{Book, LargePrint, primary_language};
use crate::sample::derived_identifier;

/// La mention sur la couverture, puis celle des pages de titre et de copyright.
pub(crate) fn mentions(lang: &str) -> (&'static str, &'static str) {
    match primary_language(lang).as_str() {
        "en" => ("Large Print", "Large print edition"),
        "de" => ("Großdruck", "Großdruckausgabe"),
        "es" => ("Letra grande", "Edición en letra grande"),
        "it" => ("Grandi caratteri", "Edizione a grandi caratteri"),
        _ => ("Gros caractères", "Édition en gros caractères"),
    }
}

/// Le livre en gros caractères, selon les réglages de `book.large_print`
/// (ou les réglages par défaut).
pub fn large_print_book(book: &Book) -> Book {
    let edition = book.large_print.clone().unwrap_or_default();
    let mut out = book.clone();
    out.settings.font_size_pt = edition.font_size_pt.clamp(LargePrint::MIN_SIZE_PT, LargePrint::MAX_SIZE_PT);
    out.settings.trim = edition.trim;
    out.settings.large_print = true;
    // Chaque édition a son ISBN : celui du livre courant ne doit pas resservir.
    out.metadata.isbn_print = edition.isbn.clone();
    out.metadata.isbn_ebook = None;
    out.metadata.identifier = derived_identifier(&book.metadata.identifier, 0x55, "gros-caracteres");
    // Plus de pages : le dos du livre courant ne convient pas non plus.
    out.cover.spine = edition.spine;
    out.large_print = Some(edition);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Block, TrimSize};

    fn book() -> Book {
        let mut book = crate::import::markdown::import_markdown("# Chapitre 1\n\nIl pleuvait.\n").unwrap();
        book.metadata.title = "Titre".into();
        book.metadata.author = "A. B.".into();
        book.metadata.isbn_print = Some("978-0-306-40615-7".into());
        let text = "La mer montait depuis trois jours et personne ne voulait encore y croire. ".repeat(6);
        book.chapters[0].blocks.extend((0..60).map(|_| Block::paragraph(text.clone())));
        book
    }

    #[test]
    fn separate_edition() {
        let book = book();
        let large = large_print_book(&book);
        assert_eq!(large.settings.font_size_pt, 16.0);
        assert_eq!(large.settings.trim, TrimSize::In6x9);
        assert_eq!(large.metadata.isbn_print, None, "l'ISBN du livre courant ne ressert pas");
        assert_ne!(large.metadata.identifier, book.metadata.identifier);
        assert_eq!(large.metadata.identifier, large_print_book(&book).metadata.identifier, "stable");
        assert_eq!(large.chapters, book.chapters);
        // Rien de l'édition dérivée ne passe dans le fichier de projet.
        assert!(!serde_json::to_string(&book).unwrap().contains("large_print"));
    }

    #[test]
    fn composition() {
        let mut book = book();
        let normal = crate::export_pdf(&book).unwrap().report;
        book.large_print = Some(LargePrint { font_size_pt: 18.0, trim: TrimSize::In7x10, ..LargePrint::default() });
        for theme in crate::themes::THEMES {
            book.settings.theme = theme.id.into();
            let large = crate::export_pdf(&large_print_book(&book)).unwrap().report;
            assert!(large.pages > normal.pages, "{} : {} pages", theme.id, large.pages);
            assert_eq!(large.width_mm.round(), 178.0);
            assert!(large.layout_warnings.is_empty(), "{:?}", large.layout_warnings);
        }
        let data = crate::export::prepare::prepare(&large_print_book(&book), crate::export::prepare::Target::Print);
        let meta = data.unwrap().meta;
        assert_eq!(meta.edition.as_deref(), Some("Édition en gros caractères"));
        assert!(meta.copyright.iter().any(|l| l == "Édition en gros caractères"));
        let (svg, report) = crate::cover::preview_cover_svg(&large_print_book(&book), false).unwrap();
        assert!(svg.contains("<svg") && report.layout.spine_mm > crate::cover::layout(&book, normal.pages).spine_mm);
    }

    #[test]
    fn sizes_below_the_large_print_threshold_are_raised() {
        let mut book = book();
        book.large_print = Some(LargePrint { font_size_pt: 9.0, ..LargePrint::default() });
        assert_eq!(large_print_book(&book).settings.font_size_pt, 16.0);
    }
}
