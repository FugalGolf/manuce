//! La police personnelle : un fichier `.ttf`, `.otf` ou `.ttc` choisi par
//! l'auteur pour le texte imprimé.
//!
//! Une police tient souvent en quatre fichiers (normal, italique, gras, gras
//! italique). L'auteur n'en choisit qu'un : [`choose`] trouve les autres dans
//! le même dossier. Le projet retient leurs emplacements, sans les copier :
//! une police achetée ne doit pas circuler avec le livre.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use ttf_parser::Permissions;
use typst::foundations::Bytes;
use typst::text::{Font, FontStyle};

use crate::Error;
use crate::images::file_name;
use crate::model::CustomFont;

/// Extensions des fichiers de police acceptés.
pub const EXTENSIONS: &[&str] = &["ttf", "otf", "ttc", "otc"];

/// À partir de cette graisse, un caractère est gras (demi-gras compris).
const BOLD: u16 = 600;

struct Face {
    path: PathBuf,
    font: Font,
}

impl Face {
    fn italic(&self) -> bool {
        is_italic(&self.font)
    }

    fn weight(&self) -> u16 {
        self.font.info().variant.weight.to_number()
    }
}

fn is_italic(font: &Font) -> bool {
    font.info().variant.style != FontStyle::Normal
}

fn faces(path: &Path) -> std::io::Result<Vec<Face>> {
    let data = Bytes::new(std::fs::read(path)?);
    Ok(Font::iter(data).map(|font| Face { path: path.to_path_buf(), font }).collect())
}

/// Les fichiers du même dossier dont le nom commence pareil : `georgia.ttf`,
/// `georgiai.ttf` ; `Garamond-Regular.otf`, `Garamond-Italic.otf`.
fn siblings(path: &Path) -> Vec<PathBuf> {
    let start = |p: &Path| -> String {
        let stem = p.file_stem().unwrap_or_default().to_string_lossy().to_lowercase();
        stem.chars().filter(|c| c.is_alphanumeric()).take(3).collect()
    };
    let is_font = |p: &Path| {
        let extension = p.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        EXTENSIONS.contains(&extension.as_str())
    };
    let wanted = start(path);
    let entries = path.parent().and_then(|dir| std::fs::read_dir(dir).ok()).into_iter().flatten();
    let mut out: Vec<PathBuf> =
        entries.flatten().map(|e| e.path()).filter(|p| p != path && is_font(p) && start(p) == wanted).collect();
    out.sort();
    out
}

/// La police que désignent ces fichiers (un seul suffit), avec son italique et
/// son gras quand on les trouve.
pub fn choose(paths: &[PathBuf]) -> Result<CustomFont, Error> {
    let mut paths = paths.iter().map(std::path::absolute).collect::<Result<Vec<_>, _>>()?;
    let unreadable = |path: &Path| {
        Error::Font(crate::tr!(
            "« {name} » n'est pas une police utilisable (formats acceptés : .ttf, .otf, .ttc)",
            name = file_name(&path.to_string_lossy())
        ))
    };
    let mut all = Vec::new();
    for path in &paths {
        let found = faces(path)?;
        if found.is_empty() {
            return Err(unreadable(path));
        }
        all.extend(found);
    }
    let Some(first) = paths.first().cloned() else {
        return Err(Error::Font(crate::tr!("aucun fichier choisi")));
    };
    let closest = |faces: &[&Face], weight: u16| -> Option<usize> {
        (0..faces.len()).min_by_key(|i| faces[*i].weight().abs_diff(weight))
    };
    // Le caractère choisi : il donne la famille, la largeur et la graisse du texte.
    let own: Vec<&Face> = all.iter().filter(|f| f.path == first).collect();
    let upright: Vec<&Face> = own.iter().copied().filter(|f| !f.italic()).collect();
    let pool = if upright.is_empty() { own } else { upright };
    let chosen = pool[closest(&pool, 400).ok_or_else(|| unreadable(&first))?];
    let family = chosen.font.info().family.clone();
    let stretch = chosen.font.info().variant.stretch;
    let weight = if chosen.italic() || chosen.weight() >= BOLD { 400 } else { chosen.weight() };

    for path in siblings(&first) {
        if !paths.contains(&path) {
            all.extend(faces(&path).unwrap_or_default());
            paths.push(path);
        }
    }
    all.retain(|f| f.font.info().family == family && f.font.info().variant.stretch == stretch);

    let mut files = BTreeSet::new();
    for italic in [false, true] {
        let style: Vec<&Face> = all.iter().filter(|f| f.italic() == italic).collect();
        let Some(regular) = closest(&style, weight).map(|i| style[i]) else { continue };
        files.insert(regular.path.clone());
        let bold: Vec<&Face> = style.into_iter().filter(|f| f.weight() >= BOLD.max(regular.weight() + 1)).collect();
        if let Some(i) = closest(&bold, 700) {
            files.insert(bold[i].path.clone());
        }
    }
    Ok(CustomFont { family, files: files.into_iter().map(|p| p.to_string_lossy().into_owned()).collect() })
}

/// Charge la police, ou explique pourquoi c'est impossible.
pub(crate) fn load(custom: &CustomFont) -> Result<Vec<Font>, String> {
    let mut fonts = Vec::new();
    for path in &custom.files {
        let found = faces(Path::new(path)).map_err(|_| {
            crate::tr!(
                "« {family} » : fichier introuvable ({path}). Choisissez-la à nouveau dans les réglages.",
                family = custom.family,
                path = path
            )
        })?;
        fonts.extend(found.into_iter().map(|f| f.font).filter(|f| f.info().family == custom.family));
    }
    if fonts.is_empty() {
        return Err(crate::tr!(
            "« {family} » ne se trouve plus dans ses fichiers. Choisissez-la à nouveau dans les réglages.",
            family = custom.family
        ));
    }
    Ok(fonts)
}

/// Ce que l'auteur doit savoir de sa police, d'après le texte composé.
pub(crate) fn warnings(family: &str, fonts: &[Font], text: &str) -> Vec<String> {
    let has_axis = |tag: &str| fonts.iter().any(|f| f.info().axes.iter().any(|a| a.tag.to_string() == tag));
    let mut out = Vec::new();
    if !fonts.iter().any(is_italic) && !has_axis("ital") && !has_axis("slnt") {
        out.push(crate::tr!(
            "La police « {family} » n'a pas d'italique : les passages en italique s'impriment comme le reste du texte.",
            family = family
        ));
    }
    if !fonts.iter().any(|f| f.info().variant.weight.to_number() >= BOLD) && !has_axis("wght") {
        out.push(crate::tr!(
            "La police « {family} » n'a pas de gras : les passages en gras s'impriment comme le reste du texte.",
            family = family
        ));
    }
    let restricted = |f: &Font| {
        ttf_parser::Face::parse(f.data(), f.index()).is_ok_and(|f| f.permissions() == Some(Permissions::Restricted))
    };
    if fonts.iter().any(restricted) {
        out.push(crate::tr!(
            "La licence de la police « {family} » interdit de l'intégrer à un document : l'imprimeur peut refuser le PDF. Vérifiez vos droits auprès de son éditeur.",
            family = family
        ));
    }
    let main = fonts.iter().find(|f| !is_italic(f)).or(fonts.first());
    let missing: BTreeSet<char> = text
        .chars()
        // Espaces et caractères invisibles : rien à dessiner.
        .filter(|c| !c.is_whitespace() && !c.is_control())
        .filter(|c| {
            !matches!(c, '\u{AD}' | '\u{200B}'..='\u{200F}' | '\u{2011}' | '\u{2060}' | '\u{FEFF}' | '\u{FFFC}')
        })
        .filter(|c| main.is_some_and(|f| !f.info().coverage.contains(u32::from(*c))))
        .collect();
    if !missing.is_empty() {
        let mut list: Vec<String> = missing.iter().take(12).map(char::to_string).collect();
        if missing.len() > list.len() {
            list.push("…".into());
        }
        out.push(crate::tr!(
            "La police « {family} » n'a pas ces caractères, qui sont pris dans une autre police : {list}",
            family = family,
            list = list.join(" ")
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::themes;

    fn setup(name: &str, files: &[&str]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("manuce-font-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let fonts = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../themes/fonts");
        for file in files {
            std::fs::copy(fonts.join(file), dir.join(file_name(file))).unwrap();
        }
        dir
    }

    fn names(font: &CustomFont) -> Vec<&str> {
        font.files.iter().map(|f| file_name(f)).collect()
    }

    fn book(font: CustomFont) -> crate::Book {
        let mut book = crate::import::markdown::import_markdown("# Un\n\nDu *texte* en **gras** : ❧ cœur.\n").unwrap();
        book.settings.font = Some(themes::CUSTOM_FONT.into());
        book.settings.custom_font = Some(font);
        book
    }

    #[test]
    fn the_whole_family_is_found_from_one_file() {
        let dir = setup(
            "family",
            &[
                "spectral/Spectral-Regular.ttf",
                "spectral/Spectral-Italic.ttf",
                "spectral/Spectral-Bold.ttf",
                "spectral/Spectral-BoldItalic.ttf",
                "alegreya/Alegreya-Regular.ttf",
            ],
        );
        let all = ["Spectral-Bold.ttf", "Spectral-BoldItalic.ttf", "Spectral-Italic.ttf", "Spectral-Regular.ttf"];
        for start in all {
            let font = choose(&[dir.join(start)]).unwrap();
            assert_eq!(font.family, "Spectral");
            assert_eq!(names(&font), all, "à partir de {start}");
        }
        std::fs::write(dir.join("faux.ttf"), b"rien").unwrap();
        assert!(matches!(choose(&[dir.join("faux.ttf")]), Err(Error::Font(_))));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn printed_with_the_chosen_font() {
        // Alegreya n'est pas la police du thème « classique » : la mise en page doit changer.
        let dir = setup("print", &["alegreya/Alegreya-Regular.ttf"]);
        let mut book = book(choose(&[dir.join("Alegreya-Regular.ttf")]).unwrap());
        let own = crate::export::pdf::plain_pages(&book);
        let report = crate::export_pdf(&book).unwrap().report;
        for expected in ["pas d'italique", "pas de gras", "❧"] {
            assert!(report.warnings.iter().any(|w| w.contains(expected)), "{expected} : {:?}", report.warnings);
        }
        assert!(report.layout_warnings.is_empty(), "{:?}", report.layout_warnings);
        assert!(crate::check::check(&book, true).iter().any(|i| i.code == "font_warning"));

        // Fichier disparu : l'aperçu se rabat sur la police du thème, l'export refuse.
        std::fs::remove_dir_all(dir).unwrap();
        assert!(matches!(crate::export_pdf(&book), Err(Error::Font(_))));
        let report = crate::export::pdf::print_report(&book).unwrap();
        assert!(report.warnings.iter().any(|w| w.contains("introuvable")), "{:?}", report.warnings);
        assert!(crate::check::check(&book, true).iter().any(|i| i.code == "font_missing"));
        assert!(crate::export_epub(&book).is_ok(), "l'ebook n'utilise pas cette police");

        book.settings.font = None;
        assert!(crate::export::pdf::plain_pages(&book) != own);
    }
}
