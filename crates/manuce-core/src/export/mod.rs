//! Exports : EPUB pour les liseuses, PDF pour l'impression, Word ou LibreOffice pour les correcteurs.

pub mod docx;
pub mod epub;
pub mod odt;
pub mod pdf;
pub mod prepare;

use std::path::Path;

use crate::Error;
use crate::model::Book;

/// Le texte du livre pour un correcteur, dans le format qu'indique l'extension
/// de `path` : LibreOffice pour `.odt`, Word sinon.
pub fn export_manuscript(book: &Book, path: &Path) -> Result<Vec<u8>, Error> {
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("odt")) {
        odt::export_odt(book)
    } else {
        docx::export_docx(book)
    }
}
