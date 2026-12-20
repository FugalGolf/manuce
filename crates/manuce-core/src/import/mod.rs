//! Import de manuscrits.

pub mod docx;
pub mod markdown;
pub(crate) mod structure;

use std::path::Path;

use crate::Error;
use crate::model::{Book, Source};

/// Extensions de fichiers que Manuce sait importer.
pub const SUPPORTED_EXTENSIONS: &[&str] = &["docx", "md", "markdown", "txt"];

/// Importe un manuscrit selon son extension.
pub fn import_file(path: impl AsRef<Path>) -> Result<Book, Error> {
    let path = path.as_ref();
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    let mut book = match ext.as_str() {
        "docx" => docx::import_docx(&std::fs::read(path)?)?,
        "md" | "markdown" | "txt" => markdown::import_markdown(&std::fs::read_to_string(path)?)?,
        "manuce" | "recto" => {
            return Err(Error::Import(crate::tr!(
                "c'est déjà un projet Manuce : ouvrez-le avec « Ouvrir » plutôt que de l'importer"
            )));
        }
        "doc" => {
            return Err(Error::Import(crate::tr!(
                "les anciens fichiers .doc ne sont pas pris en charge : enregistrez-le en .docx depuis Word"
            )));
        }
        _ => {
            return Err(Error::Import(crate::tr!(
                "format non pris en charge : .{ext} (formats acceptés : .docx, .md, .txt)",
                ext = ext
            )));
        }
    };
    if book.metadata.title.trim().is_empty() {
        book.metadata.title =
            path.file_stem().and_then(|s| s.to_str()).unwrap_or("Sans titre").replace(['_', '-'], " ");
    }
    // On retient d'où vient chaque section pour pouvoir réimporter le manuscrit plus tard.
    crate::reimport::stamp_origins(&mut book);
    // `absolute` et non `canonicalize`, qui donnerait sous Windows un chemin « \\?\C:\… ».
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    book.source = Some(Source {
        path: absolute.to_string_lossy().into_owned(),
        modified_ms: crate::reimport::file_modified_ms(path),
    });
    Ok(book)
}
