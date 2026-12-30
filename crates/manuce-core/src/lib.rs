//! # manuce-core
//!
//! Le moteur de Manuce, utilisé par la ligne de commande et par l'application.
//!
//! ```text
//!  manuscrit .docx / .md ──► import ──► Book (JSON .manuce) ──► prepare ──┬──► EPUB 3
//!                                                                         └──► Typst ──► PDF
//! ```
//!
//! - [`import`] lit les manuscrits et devine la structure (chapitres, scènes…) ;
//! - [`model`] décrit le livre, enregistré tel quel dans les fichiers `.manuce` ;
//! - [`typography`] corrige guillemets, apostrophes, tirets et espaces ;
//! - [`export`] produit l'EPUB et le PDF selon un [`themes::Theme`] ;
//! - [`reimport`] intègre une nouvelle version du manuscrit sans perdre les réglages.

pub mod box_set;
pub mod check;
pub mod cover;
pub mod export;
pub mod fonts;
pub mod i18n;
pub mod images;
pub mod import;
pub mod large_print;
pub mod model;
pub mod reimport;
pub mod sample;
pub mod themes;
pub mod typography;
pub mod versions;

pub use export::epub::export_epub;
pub use export::pdf::{PrintOutput, PrintReport, export_pdf};
pub use import::import_file;
pub use model::Book;

/// Erreurs du moteur, rédigées pour être montrées à l'auteur (dans la langue
/// de l'interface, voir [`i18n`]).
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{}", tr!("erreur de fichier : {error}", error = .0))]
    Io(#[from] std::io::Error),
    #[error("{}", tr!("fichier de projet illisible : {error}", error = .0))]
    Json(#[from] serde_json::Error),
    #[error("{}", tr!("archive illisible : {error}", error = .0))]
    Zip(#[from] zip::result::ZipError),
    #[error("{}", tr!("XML illisible : {error}", error = .0))]
    Xml(#[from] roxmltree::Error),
    #[error("{}", tr!("import impossible : {error}", error = .0))]
    Import(String),
    #[error("{}", tr!("format de projet : {error}", error = .0))]
    Format(String),
    #[error("{}", tr!("image de couverture : {error}", error = .0))]
    Image(String),
    #[error("{}", tr!("image du texte : {error}", error = .0))]
    Picture(String),
    #[error("{}", tr!("police : {error}", error = .0))]
    Font(String),
    #[error("{}", tr!("extrait : {error}", error = .0))]
    Sample(String),
    #[error("{}", tr!("coffret : {error}", error = .0))]
    BoxSet(String),
    #[error("{}", tr!("thème inconnu : {error}", error = .0))]
    UnknownTheme(String),
    #[error("{}", tr!("la mise en page PDF a échoué :\n{error}", error = .0))]
    Typst(String),
}
