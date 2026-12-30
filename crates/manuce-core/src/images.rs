//! Lecture minimale des images (JPEG, PNG) : format et dimensions en pixels,
//! sans décoder l'image. Sert à la couverture et aux images du texte : vérifier
//! leur résolution, les intégrer dans l'EPUB et le PDF, et les ranger à côté
//! du projet.

use std::io::Read;
use std::path::Path;

use crate::Error;
use crate::model::Book;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageFormat {
    Jpeg,
    Png,
}

impl ImageFormat {
    pub fn extension(self) -> &'static str {
        match self {
            ImageFormat::Jpeg => "jpg",
            ImageFormat::Png => "png",
        }
    }

    pub fn media_type(self) -> &'static str {
        match self {
            ImageFormat::Jpeg => "image/jpeg",
            ImageFormat::Png => "image/png",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImageInfo {
    pub format: ImageFormat,
    pub width: u32,
    pub height: u32,
}

/// Format et dimensions d'une image JPEG ou PNG.
pub fn image_info(data: &[u8]) -> Option<ImageInfo> {
    // PNG : signature, puis le bloc IHDR (largeur et hauteur sur 4 octets).
    if data.len() >= 24 && data.starts_with(b"\x89PNG\r\n\x1a\n") && &data[12..16] == b"IHDR" {
        let width = u32::from_be_bytes(data[16..20].try_into().ok()?);
        let height = u32::from_be_bytes(data[20..24].try_into().ok()?);
        return Some(ImageInfo { format: ImageFormat::Png, width, height });
    }
    // JPEG : on parcourt les segments jusqu'à l'en-tête de trame (SOFn).
    if data.len() >= 4 && data[0] == 0xFF && data[1] == 0xD8 {
        let mut i = 2;
        while i + 9 < data.len() {
            if data[i] != 0xFF {
                i += 1;
                continue;
            }
            let marker = data[i + 1];
            match marker {
                0xFF => i += 1,
                0x01 | 0xD0..=0xD8 => i += 2,
                0xD9 | 0xDA => break,
                _ => {
                    let len = usize::from(u16::from_be_bytes([data[i + 2], data[i + 3]]));
                    let is_frame = (0xC0..=0xCF).contains(&marker) && !matches!(marker, 0xC4 | 0xC8 | 0xCC);
                    if is_frame {
                        let height = u32::from(u16::from_be_bytes([data[i + 5], data[i + 6]]));
                        let width = u32::from(u16::from_be_bytes([data[i + 7], data[i + 8]]));
                        return Some(ImageInfo { format: ImageFormat::Jpeg, width, height });
                    }
                    i += 2 + len;
                }
            }
        }
    }
    None
}

/// Lit l'image de couverture et vérifie qu'elle est utilisable.
pub fn load_image(path: &str) -> Result<(Vec<u8>, ImageInfo), Error> {
    read_image(path).map_err(Error::Image)
}

/// Lit une image et vérifie qu'elle est utilisable ; l'erreur dit pourquoi
/// elle ne l'est pas.
pub fn read_image(path: &str) -> Result<(Vec<u8>, ImageInfo), String> {
    let data = read_bytes(path).ok_or_else(|| crate::tr!("fichier introuvable ({path})", path = path))?;
    let info = image_info(&data)
        .ok_or_else(|| crate::tr!("format non pris en charge, JPEG ou PNG uniquement ({path})", path = path))?;
    Ok((data, info))
}

/// Une image restée dans son document : le document et le nom de l'image dans
/// son archive (`manuscrit.docx#word/media/image1.png`, `manuscrit.odt#Pictures/1.png`).
fn split_embedded(path: &str) -> Option<(&str, &str)> {
    path.rsplit_once('#').filter(|(document, entry)| {
        let odt = std::path::Path::new(document).extension().is_some_and(|e| e.eq_ignore_ascii_case("odt"));
        odt || entry.starts_with("word/")
    })
}

fn read_bytes(path: &str) -> Option<Vec<u8>> {
    if let Some((document, entry)) = split_embedded(path) {
        let mut zip = zip::ZipArchive::new(std::io::BufReader::new(std::fs::File::open(document).ok()?)).ok()?;
        let mut data = Vec::new();
        zip.by_name(entry).ok()?.read_to_end(&mut data).ok()?;
        return Some(data);
    }
    std::fs::read(path).ok()
}

/// Image écrite dans une adresse `data:` (aperçus de l'application).
pub fn data_url(data: &[u8], format: ImageFormat) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = format!("data:{};base64,", format.media_type());
    out.reserve(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let n = chunk.iter().fold(0u32, |n, b| (n << 8) | u32::from(*b)) << (8 * (3 - chunk.len()));
        for i in 0..4 {
            let digit = ALPHABET[(n >> (18 - 6 * i)) as usize & 63];
            out.push(if i <= chunk.len() { char::from(digit) } else { '=' });
        }
    }
    out
}

/// Nom de fichier d'une image, pour l'afficher à l'auteur.
pub fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// Range à côté du projet (dossier `<projet>-images`) les images du texte qui
/// n'y sont pas : celles d'un document Word, ou choisies ailleurs sur
/// l'ordinateur. Le livre ne dépend ainsi plus du manuscrit ni du dossier
/// « Téléchargements », et le dossier du projet se copie d'un bloc.
///
/// Renvoie les chemins changés (ancien, nouveau). Une image illisible, ou un
/// dossier où l'on ne peut pas écrire, garde son chemin : le contrôle avant
/// publication le signale, et l'enregistrement du texte n'est jamais bloqué.
pub fn gather(book: &mut Book, project: &Path) -> Vec<(String, String)> {
    let Some(project) = std::path::absolute(project).ok() else { return Vec::new() };
    let (Some(dir), Some(stem)) = (project.parent(), project.file_stem()) else { return Vec::new() };
    let target = dir.join(format!("{}-images", stem.to_string_lossy()));
    let mut moved: Vec<(String, String)> = Vec::new();
    for picture in book.pictures_mut() {
        let old = picture.path.clone();
        if old.is_empty() || (split_embedded(&old).is_none() && Path::new(&old).starts_with(dir)) {
            continue;
        }
        let new = match moved.iter().find(|(o, _)| *o == old) {
            Some((_, new)) => new.clone(),
            None => {
                let Some(new) = read_bytes(&old).and_then(|data| store(&target, file_name(&old), &data)) else {
                    continue;
                };
                moved.push((old, new.clone()));
                new
            }
        };
        picture.path = new;
    }
    moved
}

/// Écrit une image dans `dir`. Un fichier du même nom est repris s'il a le même
/// contenu ; sinon, l'image reçoit un numéro (rien n'est jamais remplacé).
fn store(dir: &Path, name: &str, data: &[u8]) -> Option<String> {
    std::fs::create_dir_all(dir).ok()?;
    let (stem, ext) = name.rsplit_once('.').unwrap_or((name, "img"));
    for n in 1.. {
        let candidate = dir.join(if n == 1 { format!("{stem}.{ext}") } else { format!("{stem}-{n}.{ext}") });
        match std::fs::read(&candidate) {
            Ok(existing) if existing == data => return Some(candidate.to_string_lossy().into_owned()),
            Ok(_) => continue,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                std::fs::write(&candidate, data).ok()?;
                return Some(candidate.to_string_lossy().into_owned());
            }
            Err(_) => return None,
        }
    }
    None
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Petit PNG valide de `w` × `h` pixels (une seule couleur).
    pub(crate) fn tiny_png(w: u32, h: u32) -> Vec<u8> {
        fn crc32(data: &[u8]) -> u32 {
            let mut crc = 0xFFFF_FFFFu32;
            for &b in data {
                crc ^= u32::from(b);
                for _ in 0..8 {
                    crc = if crc & 1 == 1 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
                }
            }
            !crc
        }
        fn adler32(data: &[u8]) -> u32 {
            let (mut a, mut b) = (1u32, 0u32);
            for &d in data {
                a = (a + u32::from(d)) % 65521;
                b = (b + a) % 65521;
            }
            (b << 16) | a
        }
        fn chunk(out: &mut Vec<u8>, kind: &[u8], data: &[u8]) {
            out.extend((data.len() as u32).to_be_bytes());
            let mut body = kind.to_vec();
            body.extend(data);
            out.extend(&body);
            out.extend(crc32(&body).to_be_bytes());
        }
        // Données brutes : chaque ligne = filtre 0 + pixels RVB.
        let row: Vec<u8> = std::iter::once(0).chain([180, 60, 40].repeat(w as usize)).collect();
        let raw = row.repeat(h as usize);
        // Compression « stockée » (zlib sans compression), par blocs de 65535 octets.
        let mut z = vec![0x78, 0x01];
        let blocks: Vec<&[u8]> = raw.chunks(65535).collect();
        for (k, block) in blocks.iter().enumerate() {
            z.push(u8::from(k == blocks.len() - 1));
            let len = block.len() as u16;
            z.extend(len.to_le_bytes());
            z.extend((!len).to_le_bytes());
            z.extend(*block);
        }
        z.extend(adler32(&raw).to_be_bytes());
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut ihdr = Vec::new();
        ihdr.extend(w.to_be_bytes());
        ihdr.extend(h.to_be_bytes());
        ihdr.extend([8, 2, 0, 0, 0]);
        chunk(&mut out, b"IHDR", &ihdr);
        chunk(&mut out, b"IDAT", &z);
        chunk(&mut out, b"IEND", &[]);
        out
    }

    #[test]
    fn reads_png_size() {
        let info = image_info(&tiny_png(30, 20)).unwrap();
        assert_eq!((info.format, info.width, info.height), (ImageFormat::Png, 30, 20));
    }

    #[test]
    fn reads_jpeg_size() {
        // En-tête JPEG minimal : SOI, APP0 (court), SOF0 avec hauteur 600 et largeur 400.
        let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x04, 0x00, 0x00];
        jpeg.extend([0xFF, 0xC0, 0x00, 0x11, 0x08, 0x02, 0x58, 0x01, 0x90, 0x03]);
        jpeg.extend([0u8; 16]);
        let info = image_info(&jpeg).unwrap();
        assert_eq!((info.format, info.width, info.height), (ImageFormat::Jpeg, 400, 600));
    }

    #[test]
    fn rejects_other_formats() {
        assert!(image_info(b"GIF89a....").is_none());
    }

    #[test]
    fn base64_data_url() {
        for (data, end) in [(&b"M"[..], "TQ=="), (b"Ma", "TWE="), (b"Man", "TWFu"), (b"Manu", "TWFudQ==")] {
            assert_eq!(data_url(data, ImageFormat::Png), format!("data:image/png;base64,{end}"));
        }
    }

    /// Un livre avec une carte, une image du texte et la même image répétée,
    /// importé d'un Markdown rangé dans un dossier à part.
    pub(crate) fn illustrated(name: &str) -> (std::path::PathBuf, Book) {
        let dir = std::env::temp_dir().join(format!("manuce-{name}-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("ailleurs/mes images")).unwrap();
        std::fs::write(dir.join("ailleurs/mes images/carte.png"), tiny_png(60, 90)).unwrap();
        std::fs::write(dir.join("ailleurs/baie.png"), tiny_png(80, 40)).unwrap();
        let md = "![La carte](mes%20images/carte.png \"L'archipel\")\n\n# Chapitre 1 : Un\n\n![](baie.png)\n\n\
                  Il pleuvait ![Vue](baie.png) fort.\n\nFin.\n";
        std::fs::write(dir.join("ailleurs/livre.md"), md).unwrap();
        let book = crate::import_file(dir.join("ailleurs/livre.md")).unwrap();
        (dir, book)
    }

    #[test]
    fn saving_gathers_pictures_next_to_the_project() {
        let (dir, mut book) = illustrated("gather");
        let project = dir.join("projet/roman.manuce");
        std::fs::create_dir_all(dir.join("projet/roman-images")).unwrap();
        // Un autre fichier du même nom n'est jamais écrasé.
        std::fs::write(dir.join("projet/roman-images/carte.png"), b"autre").unwrap();
        let moved = gather(&mut book, &project);
        assert_eq!(moved.len(), 2, "{moved:?}");
        assert_eq!(std::fs::read(dir.join("projet/roman-images/carte.png")).unwrap(), b"autre");
        assert!(gather(&mut book, &project).is_empty(), "déjà rangées");
        book.save(&project).unwrap();
        let json = std::fs::read_to_string(&project).unwrap();
        assert!(json.contains("\"path\": \"roman-images/carte-2.png\""), "{json}");
        std::fs::remove_dir_all(dir.join("ailleurs")).unwrap();
        let mut loaded = Book::load(&project).unwrap();
        assert_eq!(loaded.pictures_mut().filter(|p| read_image(&p.path).is_ok()).count(), 3);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn missing_picture_stops_exports_but_not_previews() {
        let (dir, mut book) = illustrated("missing");
        book.pictures_mut().next().unwrap().path = "/nulle/part.png".into();
        assert!(matches!(crate::export_epub(&book), Err(Error::Picture(_))));
        assert!(matches!(crate::export_pdf(&book), Err(Error::Picture(_))));
        let report = crate::export::pdf::print_report(&book).unwrap();
        assert!(report.warnings.iter().any(|w| w.contains("/nulle/part.png")));
        let issues = crate::check::check(&book, false);
        assert!(issues.iter().any(|i| i.code == "image_unreadable" && i.chapter == Some(0) && i.block == Some(0)));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn pictures_in_the_exports() {
        let (dir, mut book) = illustrated("exports");
        assert_eq!(book.chapters.len(), 2);
        assert!(book.chapters[0].is_plate());
        let types: Vec<bool> = book.chapters[1].blocks.iter().map(|b| b.inlines().is_none()).collect();
        assert_eq!(types, [true, false, true, false], "l'image au milieu d'une phrase suit son paragraphe");
        book.pictures_mut().next().unwrap().full_page = true;
        book.pictures_mut().skip(1).for_each(|p| p.width = 50);
        let data = crate::export::prepare::prepare(&book, crate::export::prepare::Target::Print).unwrap();
        assert_eq!(data.images.len(), 2, "une image répétée n'est intégrée qu'une fois");
        assert!(data.chapters[1].first_body, "la page 1 est celle du premier chapitre, pas de la carte");
        let pdf = crate::export_pdf(&book).unwrap();
        assert_eq!(pdf.report.pages, 5); // titre, copyright, carte, blanche, chapitre
        assert!(pdf.report.layout_warnings.is_empty(), "{:?}", pdf.report.layout_warnings);
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(crate::export_epub(&book).unwrap())).unwrap();
        let mut read = |name: &str| {
            let mut s = String::new();
            zip.by_name(name).unwrap().read_to_string(&mut s).unwrap();
            s
        };
        assert!(read("OEBPS/text/ch-001.xhtml").contains("<figcaption>L’archipel</figcaption>"));
        assert!(read("OEBPS/content.opf").contains("href=\"images/img-002.png\" media-type=\"image/png\""));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn pictures_survive_word_and_keep_their_settings() {
        pictures_survive("docx");
    }

    #[test]
    fn pictures_survive_libreoffice_and_keep_their_settings() {
        pictures_survive("odt");
    }

    fn pictures_survive(extension: &str) {
        use crate::export::{docx::adopt_as_manuscript, export_manuscript};
        let (dir, mut book) = illustrated(extension);
        book.pictures_mut().next().unwrap().full_page = true;
        book.pictures_mut().nth(1).unwrap().width = 40;
        let path = dir.join("relecture").with_extension(extension);
        std::fs::write(&path, export_manuscript(&book, &path).unwrap()).unwrap();
        adopt_as_manuscript(&mut book, &path).unwrap();
        let mut fresh = crate::import_file(&path).unwrap();
        let widths: Vec<u8> = fresh.pictures_mut().map(|p| p.width).collect();
        // La carte, très haute, est réduite dans Word pour tenir sur la page ; le
        // réimport lui rend sa largeur (vérifié plus bas).
        assert_eq!(widths, [94, 40, 100]);
        assert!(fresh.pictures_mut().all(|p| read_image(&p.path).is_ok()), "lues dans le document");
        let (after, report) = crate::reimport::reimport(&book, fresh);
        assert_eq!((report.unchanged, report.updated.len()), (2, 0), "{report:?}");
        for (a, b) in after.chapters.iter().zip(&book.chapters) {
            assert_eq!((a.kind, a.numbered, &a.title, &a.blocks), (b.kind, b.numbered, &b.title, &b.blocks));
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
