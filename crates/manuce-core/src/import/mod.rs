//! Import de manuscrits.

pub mod docx;
pub mod markdown;
pub mod odt;
pub(crate) mod structure;

pub use structure::strip_repeated_number;

use std::path::Path;

use crate::Error;
use crate::model::{Book, Source};

/// Extensions de fichiers que Manuce sait importer.
pub const SUPPORTED_EXTENSIONS: &[&str] = &["docx", "odt", "md", "markdown", "txt"];

/// Importe un manuscrit selon son extension.
pub fn import_file(path: impl AsRef<Path>) -> Result<Book, Error> {
    let path = path.as_ref();
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    let mut book = match ext.as_str() {
        "docx" => docx::import_docx(&std::fs::read(path)?)?,
        "odt" => odt::import_odt(&std::fs::read(path)?)?,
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
                "format non pris en charge : .{ext} (formats acceptés : .docx, .odt, .md, .txt)",
                ext = ext
            )));
        }
    };
    if book.metadata.title.trim().is_empty() {
        book.metadata.title =
            path.file_stem().and_then(|s| s.to_str()).unwrap_or("Sans titre").replace(['_', '-'], " ");
    }
    // Les images : dans le document Word ou LibreOffice lui-même, ou à côté du texte Markdown.
    // `absolute` et non `canonicalize`, qui donnerait sous Windows un chemin « \\?\C:\… ».
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    for picture in book.pictures_mut() {
        if picture.path.starts_with('#') {
            picture.path.insert_str(0, &absolute.to_string_lossy());
        } else if !picture.path.contains("://") {
            if let Some(dir) = absolute.parent() {
                picture.path = dir.join(&picture.path).to_string_lossy().into_owned();
            }
            picture.digest = std::fs::read(&picture.path).ok().map(|data| crate::reimport::fnv1a32(&data));
        }
    }
    // On retient d'où vient chaque section pour pouvoir réimporter le manuscrit plus tard.
    crate::reimport::stamp_origins(&mut book);
    book.source = Some(Source {
        path: absolute.to_string_lossy().into_owned(),
        modified_ms: crate::reimport::file_modified_ms(path),
    });
    Ok(book)
}
