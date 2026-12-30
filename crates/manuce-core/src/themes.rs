//! Thèmes de mise en page.
//!
//! Un thème est fait de deux fichiers :
//! - `print.typ` : la mise en page imprimée, écrite en Typst. Elle s'appuie
//!   sur `themes/base.typ`, qui fournit la mécanique commune (pages de titre,
//!   en-têtes, pages blanches, table des matières) ;
//! - `ebook.css` : la feuille de style de l'EPUB, ajoutée après `themes/base.css`.
//!
//! Pour créer un thème, copiez `themes/classique`, modifiez-le et ajoutez-le
//! à [`THEMES`] ci-dessous.

use serde::Serialize;

use crate::Error;

/// Mécanique commune à tous les thèmes imprimés.
pub const BASE_TYP: &str = include_str!("../../../themes/base.typ");
/// Styles communs à tous les ebooks.
pub const BASE_CSS: &str = include_str!("../../../themes/base.css");

/// Police de texte embarquée (sous licence libre OFL, voir `themes/fonts`).
#[derive(Debug, Clone, Serialize)]
pub struct BookFont {
    pub id: &'static str,
    /// Nom de la famille, tel que Typst la connaît.
    pub family: &'static str,
    #[serde(skip)]
    pub files: &'static [&'static [u8]],
}

macro_rules! font_files {
    ($($path:literal),+ $(,)?) => {
        &[$(include_bytes!(concat!("../../../themes/fonts/", $path)) as &[u8]),+]
    };
}

/// Polices proposées pour le texte imprimé. Libertinus est fournie par Typst.
pub static FONTS: &[BookFont] = &[
    BookFont { id: "libertinus", family: "Libertinus Serif", files: &[] },
    BookFont {
        id: "eb-garamond",
        family: "EB Garamond",
        files: font_files![
            "eb-garamond/EBGaramond-Regular.ttf",
            "eb-garamond/EBGaramond-Italic.ttf",
            "eb-garamond/EBGaramond-Bold.ttf",
            "eb-garamond/EBGaramond-BoldItalic.ttf",
        ],
    },
    BookFont {
        id: "alegreya",
        family: "Alegreya",
        files: font_files![
            "alegreya/Alegreya-Regular.ttf",
            "alegreya/Alegreya-Italic.ttf",
            "alegreya/Alegreya-Bold.ttf",
            "alegreya/Alegreya-BoldItalic.ttf",
        ],
    },
    BookFont {
        id: "spectral",
        family: "Spectral",
        files: font_files![
            "spectral/Spectral-Regular.ttf",
            "spectral/Spectral-Italic.ttf",
            "spectral/Spectral-Bold.ttf",
            "spectral/Spectral-BoldItalic.ttf",
        ],
    },
];

/// Polices réservées aux titres des thèmes.
pub static TITLE_FONTS: &[&[u8]] = font_files!["barlow-condensed/BarlowCondensed-SemiBold.ttf"];

/// Valeur de `settings.font` pour la police personnelle (`settings.custom_font`).
pub const CUSTOM_FONT: &str = "custom";

pub fn font(id: &str) -> Option<&'static BookFont> {
    FONTS.iter().find(|f| f.id == id)
}

#[derive(Debug, Clone, Serialize)]
pub struct Theme {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    #[serde(skip)]
    pub print_typ: &'static str,
    #[serde(skip)]
    pub ebook_css: &'static str,
    /// Ornement de changement de scène.
    pub scene_break: &'static str,
}

impl Theme {
    /// Feuille de style complète de l'ebook.
    pub fn full_css(&self) -> String {
        format!("{BASE_CSS}\n/* Thème : {} */\n{}", self.name, self.ebook_css)
    }
}

pub static THEMES: &[Theme] = &[
    Theme {
        id: "classique",
        name: crate::tr_noop!("Classique"),
        description: crate::tr_noop!(
            "Titres centrés, numéro de chapitre en capitales espacées, premier mot en petites capitales."
        ),
        print_typ: include_str!("../../../themes/classique/print.typ"),
        ebook_css: include_str!("../../../themes/classique/ebook.css"),
        scene_break: "*\u{2003}*\u{2003}*",
    },
    Theme {
        id: "moderne",
        name: crate::tr_noop!("Moderne"),
        description: crate::tr_noop!("Grand numéro de chapitre, titres alignés à gauche, en-têtes discrets."),
        print_typ: include_str!("../../../themes/moderne/print.typ"),
        ebook_css: include_str!("../../../themes/moderne/ebook.css"),
        scene_break: "\u{2022}\u{2003}\u{2022}\u{2003}\u{2022}",
    },
    Theme {
        id: "aldin",
        name: crate::tr_noop!("Aldin"),
        description: crate::tr_noop!(
            "Garamond, titres en italique et fleurons : l'esprit des livres d'Alde Manuce. Littérature, poésie, romans historiques."
        ),
        print_typ: include_str!("../../../themes/aldin/print.typ"),
        ebook_css: include_str!("../../../themes/aldin/ebook.css"),
        scene_break: "\u{2767}",
    },
    Theme {
        id: "conte",
        name: crate::tr_noop!("Conte"),
        description: crate::tr_noop!(
            "Alegreya, chaleureuse et très lisible, titres encadrés de filets. Imaginaire, jeunesse, romances."
        ),
        print_typ: include_str!("../../../themes/conte/print.typ"),
        ebook_css: include_str!("../../../themes/conte/ebook.css"),
        scene_break: "\u{2042}",
    },
    Theme {
        id: "suspense",
        name: crate::tr_noop!("Suspense"),
        description: crate::tr_noop!(
            "Spectral pour le texte, titres en capitales étroites et grand numéro. Policiers, thrillers, documents."
        ),
        print_typ: include_str!("../../../themes/suspense/print.typ"),
        ebook_css: include_str!("../../../themes/suspense/ebook.css"),
        scene_break: "\u{25C6}",
    },
];

pub fn get(id: &str) -> Result<&'static Theme, Error> {
    THEMES.iter().find(|t| t.id == id).ok_or_else(|| Error::UnknownTheme(id.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::pdf::export_pdf;
    use crate::import::markdown::import_markdown;

    /// Chaque thème compose un livre avec parties, lettrines et table des
    /// matières sans avertissement, avec sa police comme avec une autre.
    #[test]
    fn every_theme_typesets_a_full_book() {
        let mut book = import_markdown(
            "---\ntitre: Essai\nauteur: A. B.\n---\n# Première partie : L'été\n\n# Chapitre 1 : Un\n\nBonjour *vous*[^1].\n\n\
             ***\n\n## Intertitre\n\nSuite.\n\n# Chapitre 2\n\nSans titre.\n\n# Deuxième partie\n\n# Épilogue\n\nFin.\n\n[^1]: Note.\n",
        )
        .unwrap();
        book.settings.drop_cap = crate::model::DropCap::ThreeLines;
        book.settings.pages.toc_print = true;
        for (theme, font) in THEMES.iter().zip([None, Some("spectral"), None, Some("libertinus"), None]) {
            book.settings.theme = theme.id.into();
            book.settings.font = font.map(str::to_string);
            let out = export_pdf(&book).unwrap_or_else(|e| panic!("{} : {e}", theme.id));
            assert!(out.report.layout_warnings.is_empty(), "{} : {:?}", theme.id, out.report.layout_warnings);
        }
    }

    /// Les repères de l'aperçu disent où est chaque paragraphe, sans déplacer
    /// une seule lettre : l'aperçu reste identique au livre exporté.
    #[test]
    fn preview_places_do_not_change_the_pages() {
        let long = "Une phrase assez longue pour remplir plusieurs lignes de la page. ".repeat(25);
        let mut book = import_markdown(&format!(
            "---\ntitre: Essai\nauteur: A. B.\n---\n# Première partie : L'été\n\n# Chapitre 1 : Un\n\nBonjour *vous*[^1]. {long}\n\n\
             {long}\n\n***\n\n## Intertitre\n\n{long}\n\n> {long}\n\n{long}\n\n# Chapitre 2\n\n{long}\n\nFin.\n\n[^1]: Note.\n"
        ))
        .unwrap();
        // Un paragraphe vide n'est pas composé, mais compte dans les indices.
        let empty = crate::model::Block::Paragraph { inlines: Vec::new(), align: Default::default() };
        book.chapters[1].blocks.insert(1, empty);
        for theme in THEMES {
            for lines in [crate::model::DropCap::None, crate::model::DropCap::ThreeLines] {
                book.settings.theme = theme.id.into();
                book.settings.drop_cap = lines;
                let preview = crate::export::pdf::preview(&book).unwrap();
                let plain = crate::export::pdf::plain_pages(&book);
                assert!(preview.pages(0, 999) == plain, "{} : les repères changent la mise en page", theme.id);

                let chapter = &book.chapters[1];
                let found: Vec<_> = preview.places.iter().filter(|p| p.section == chapter.id).collect();
                let blocks: Vec<_> = found.iter().filter_map(|p| p.block).collect();
                let expected: Vec<_> = (0..=chapter.blocks.len()).filter(|i| *i != 1).collect();
                assert_eq!(blocks, expected, "{}", theme.id);
                assert!(found.windows(2).all(|w| (w[0].page, w[0].y) <= (w[1].page, w[1].y)), "{found:?}");
                assert_eq!(preview.page_of(&chapter.id, None), Some(found[0].page));
                // Le paragraphe vide renvoie à celui qui le précède.
                assert_eq!(preview.page_of(&chapter.id, Some(1)), preview.page_of(&chapter.id, Some(0)));
                assert!(preview.page_of(&book.chapters[2].id, None) > preview.page_of(&chapter.id, Some(0)));
                assert_eq!(preview.page_of("inconnu", None), None);
            }
        }
    }
}
