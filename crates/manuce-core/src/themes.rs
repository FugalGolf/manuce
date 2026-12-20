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
];

pub fn get(id: &str) -> Result<&'static Theme, Error> {
    THEMES.iter().find(|t| t.id == id).ok_or_else(|| Error::UnknownTheme(id.to_string()))
}
