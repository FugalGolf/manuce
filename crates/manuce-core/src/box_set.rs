//! Le coffret : plusieurs tomes d'une série réunis dans un seul ebook.
//!
//! Comme l'extrait gratuit, c'est un livre dérivé ([`Book`]), que l'on exporte
//! ensuite en EPUB. Chaque tome s'ouvre sur sa propre page
//! ([`ChapterKind::Volume`]) et garde la numérotation de ses chapitres. Le
//! thème et les réglages sont ceux du livre qui porte le coffret ; les tomes
//! sont relus à chaque export, donc toujours à jour.

use crate::export::prepare::{labels_for, volume_label};
use crate::images::load_image;
use crate::model::{Block, Book, BoxSet, Chapter, ChapterKind, Cover, Inline, Link, Picture, primary_language};
use crate::sample::derived_identifier;
use crate::{Error, tr};

/// Largeur de la couverture d'un tome sur sa page, en pourcentage du texte.
const COVER_WIDTH: u8 = 60;

/// Un coffret prêt à exporter, et ce qu'il faut vérifier avant de le publier.
#[derive(Debug)]
pub struct Assembled {
    pub book: Book,
    pub volumes: usize,
    pub warnings: Vec<String>,
}

/// Le coffret décrit par `book.box_set`. Un tome sans chemin est `book` lui-même.
pub fn box_set_book(book: &Book) -> Result<Assembled, Error> {
    let set = book.box_set.clone().unwrap_or_default();
    let volumes = set
        .volumes
        .iter()
        .map(|path| {
            if path.is_empty() {
                return Ok(book.clone());
            }
            Book::load(path).map_err(|e| {
                let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
                Error::BoxSet(format!("{name} : {e}"))
            })
        })
        .collect::<Result<Vec<Book>, Error>>()?;
    assemble(book, &set, &volumes)
}

/// Réunit `volumes` dans un seul livre, avec les réglages de `base`.
pub fn assemble(base: &Book, set: &BoxSet, volumes: &[Book]) -> Result<Assembled, Error> {
    if volumes.len() < 2 {
        return Err(Error::BoxSet(tr!("il faut au moins deux tomes")));
    }
    if set.title.trim().is_empty() {
        return Err(Error::BoxSet(tr!("donnez un titre au coffret")));
    }
    let lang = primary_language(&base.metadata.language);
    let mut warnings = Vec::new();
    let mut out = base.clone();
    out.chapters = Vec::new();
    out.store_links = Vec::new();

    let authors = distinct(volumes.iter().map(|v| v.metadata.author.trim()));
    for (i, volume) in volumes.iter().enumerate() {
        let n = i + 1;
        let title = volume.metadata.title.trim();
        if volumes[..i].iter().any(|v| v.chapters == volume.chapters) {
            warnings.push(tr!("« {title} » a le même texte qu'un tome précédent.", title = title));
        }
        if primary_language(&volume.metadata.language) != lang {
            warnings.push(tr!(
                "« {title} » n'est pas dans la même langue que le coffret : ses guillemets et ses espaces suivront la langue du coffret.",
                title = title
            ));
        }
        out.chapters.push(opening(volume, n as u32, &lang, set.show_covers, &mut warnings));

        let prefix = format!("t{n}-");
        for ch in &volume.chapters {
            // Un même auteur ne se présente qu'une fois, à la fin du coffret.
            let closing = matches!(ch.kind, ChapterKind::AboutAuthor | ChapterKind::AlsoBy);
            if closing && authors.len() == 1 {
                continue;
            }
            out.chapters.push(renamed(ch, &prefix));
        }
        out.store_links.extend(volume.store_links.iter().cloned().map(|mut link| {
            link.id.insert_str(0, &prefix);
            link
        }));
    }
    if authors.len() == 1 {
        for kind in [ChapterKind::AboutAuthor, ChapterKind::AlsoBy] {
            // Le dernier tome qui en parle est le plus à jour.
            if let Some((i, v)) = volumes.iter().enumerate().rfind(|(_, v)| v.chapters.iter().any(|c| c.kind == kind)) {
                let prefix = format!("t{}-", i + 1);
                out.chapters.extend(v.chapters.iter().filter(|c| c.kind == kind).map(|c| renamed(c, &prefix)));
            }
        }
    }

    let m = &mut out.metadata;
    m.title = set.title.trim().to_string();
    m.subtitle = None;
    m.author = authors.join(", ");
    m.identifier = derived_identifier(&m.identifier, 0x3C, "coffret");
    m.isbn_ebook = set.isbn.clone();
    m.isbn_print = None;
    m.description = None;
    m.year = volumes.iter().filter_map(|v| v.metadata.year).max();
    // Une mention rédigée pour un tome peut contenir son ISBN.
    m.copyright_notice = m
        .copyright_notice
        .take()
        .map(|notice| notice.lines().filter(|l| !l.to_uppercase().contains("ISBN")).collect::<Vec<_>>().join("\n"));
    out.cover = Cover { front_image: set.cover_image.clone().filter(|p| !p.is_empty()), ..Cover::default() };
    match &out.cover.front_image {
        None => warnings.push(tr!("Le coffret n'a pas d'image de couverture : les boutiques en demandent une.")),
        Some(path) => warnings.extend(load_image(path).err().map(|e| e.to_string())),
    }
    out.source = None;
    out.large_print = None;
    out.box_set = None;
    Ok(Assembled { book: out, volumes: volumes.len(), warnings })
}

fn distinct<'a>(names: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
    let mut out: Vec<&str> = Vec::new();
    for name in names {
        if !name.is_empty() && !out.iter().any(|o| o.to_lowercase() == name.to_lowercase()) {
            out.push(name);
        }
    }
    out
}

/// La page qui ouvre un tome : « Tome 1 », son titre et sa couverture.
fn opening(volume: &Book, n: u32, lang: &str, show_cover: bool, warnings: &mut Vec<String>) -> Chapter {
    let m = &volume.metadata;
    let title = m.title.trim();
    let mut blocks = Vec::new();
    if let Some(path) = volume.cover.front_image.as_deref().filter(|p| show_cover && !p.is_empty()) {
        match load_image(path) {
            Ok(_) => blocks.push(Block::Image(Picture {
                path: path.to_string(),
                alt: Some(format!("{} : {title}", labels_for(lang).cover)),
                caption: None,
                width: COVER_WIDTH,
                full_page: false,
                digest: None,
            })),
            Err(e) => warnings.push(format!("{title} : {e}")),
        }
    }
    Chapter {
        id: format!("t{n}"),
        kind: ChapterKind::Volume,
        title: Some(title.to_string()).filter(|t| !t.is_empty()),
        // Un sous-titre « Tome 1 » répéterait la ligne du dessus.
        subtitle: m.subtitle.clone().filter(|s| !names_volume(s, n, lang, true)),
        // Un titre comme « Les Îles, tome 1 » se suffit.
        numbered: !names_volume(title, n, lang, false),
        blocks,
        origin: None,
    }
}

/// Le texte dit-il déjà « tome 1 » ? `only` : et rien d'autre.
fn names_volume(text: &str, n: u32, lang: &str, only: bool) -> bool {
    let words: Vec<String> =
        text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect();
    let own = volume_label(n, lang).to_lowercase();
    let own = own.split(' ').next().unwrap_or_default();
    let number = n.to_string();
    let found = words.windows(2).any(|w| {
        w[1] == number && (w[0] == own || ["tome", "volume", "vol", "livre", "book", "band"].contains(&w[0].as_str()))
    });
    found && (!only || words.len() == 2)
}

/// Le chapitre, avec des identifiants propres à son tome.
fn renamed(ch: &Chapter, prefix: &str) -> Chapter {
    fn links(inlines: &mut [Inline], prefix: &str) {
        for inline in inlines {
            match inline {
                Inline::Text { link: Some(Link::Store { store }), .. } => store.insert_str(0, prefix),
                Inline::Note { inlines } => links(inlines, prefix),
                _ => {}
            }
        }
    }
    let mut ch = ch.clone();
    ch.id.insert_str(0, prefix);
    ch.origin = None;
    for block in &mut ch.blocks {
        if let Some(inlines) = block.inlines_mut() {
            links(inlines, prefix);
        }
    }
    ch
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::epub::export_epub;
    use crate::import::markdown::import_markdown;
    use crate::model::StoreLink;
    use std::io::{Cursor, Read};

    fn volume(title: &str) -> Book {
        import_markdown(&format!(
            "---\ntitre: {title}\nauteur: A. B.\n---\n# Dédicace\n\nÀ toi.\n\n# Partie 1\n\n# Chapitre 1\n\n{title} commence.\n\n\
             # Chapitre 2\n\nSuite.\n\n# Remerciements\n\nMerci.\n\n# À propos de l'auteur\n\nBio de {title}.\n"
        ))
        .unwrap()
    }

    fn set() -> BoxSet {
        BoxSet { title: "Intégrale".into(), volumes: vec![String::new(), String::new()], ..BoxSet::default() }
    }

    fn file(epub: Vec<u8>, name: &str) -> String {
        let mut text = String::new();
        let mut zip = zip::ZipArchive::new(Cursor::new(epub)).unwrap();
        zip.by_name(name).unwrap().read_to_string(&mut text).unwrap();
        text
    }

    #[test]
    fn volumes_keep_their_numbering() {
        let (one, two) = (volume("Le départ"), volume("Le retour, tome 2"));
        let done = assemble(&one, &set(), &[one.clone(), two]).unwrap();
        let book = &done.book;
        assert_eq!(book.metadata.title, "Intégrale");
        assert_ne!(book.metadata.identifier, one.metadata.identifier);
        let ids: std::collections::HashSet<_> = book.chapters.iter().map(|c| &c.id).collect();
        assert_eq!(ids.len(), book.chapters.len(), "identifiants uniques");
        // Une seule page sur l'auteur, celle du dernier tome, à la fin.
        let about: Vec<_> = book.chapters.iter().filter(|c| c.kind == ChapterKind::AboutAuthor).collect();
        assert_eq!(about.len(), 1);
        assert_eq!(about[0].blocks[0].plain_text(), "Bio de Le retour, tome 2.");

        let nav = file(export_epub(book).unwrap(), "OEBPS/nav.xhtml");
        assert!(nav.contains("Tome 1\u{A0}: Le départ</a>"), "{nav}");
        assert!(nav.contains(">Le retour, tome 2</a>"), "pas de « Tome 2 : … tome 2 »");
        assert_eq!(nav.matches(">Chapitre 1</a>").count(), 2, "la numérotation repart à chaque tome");
        assert_eq!(nav.matches(">Première partie</a>").count(), 2);
        // Trois niveaux : tome, partie, chapitre ; l'auteur est hors des tomes.
        let depth = |needle: &str| {
            let before = &nav[..nav.find(needle).unwrap()];
            before.matches("<ol").count() - before.matches("</ol>").count()
        };
        assert_eq!((depth("Le départ"), depth("Première partie"), depth("Chapitre 1")), (1, 2, 3));
        assert_eq!((depth("Remerciements"), depth("À propos de")), (2, 1));
        let ncx = file(export_epub(book).unwrap(), "OEBPS/toc.ncx");
        assert!(ncx.contains("name=\"dtb:depth\" content=\"3\""));
    }

    #[test]
    fn store_links_do_not_collide() {
        let mut volumes = [volume("Un"), volume("Deux")];
        for (i, v) in volumes.iter_mut().enumerate() {
            let link = Link::Store { store: "suite".into() };
            v.store_links =
                vec![StoreLink { id: "suite".into(), default_url: format!("https://x.fr/{i}"), ..Default::default() }];
            let mut text = Inline::text("lire la suite");
            if let Inline::Text { link: l, .. } = &mut text {
                *l = Some(link);
            }
            v.chapters.iter_mut().find(|c| c.kind == ChapterKind::Acknowledgments).unwrap().blocks =
                vec![Block::Paragraph { inlines: vec![text], align: Default::default() }];
        }
        let book = assemble(&volumes[0], &set(), &volumes).unwrap().book;
        for (i, prefix) in ["t1-", "t2-"].iter().enumerate() {
            let id = &book
                .chapters
                .iter()
                .find(|c| c.kind == ChapterKind::Acknowledgments && c.id.starts_with(prefix))
                .unwrap()
                .id;
            let html = file(export_epub(&book).unwrap(), &format!("OEBPS/text/{id}.xhtml"));
            assert!(html.contains(&format!("https://x.fr/{i}")));
        }
    }

    #[test]
    fn different_authors_and_mistakes() {
        let one = volume("Un");
        assert!(assemble(&one, &set(), std::slice::from_ref(&one)).is_err());
        assert!(assemble(&one, &BoxSet::default(), &[one.clone(), volume("Deux")]).is_err(), "sans titre");
        let same = assemble(&one, &set(), &[one.clone(), one.clone()]).unwrap();
        assert!(same.warnings.iter().any(|w| w.contains("même texte")));
        let mut other = volume("Deux");
        other.metadata.author = "C. D.".into();
        let book = assemble(&one, &set(), &[one.clone(), other]).unwrap().book;
        assert_eq!(book.metadata.author, "A. B., C. D.");
        assert_eq!(book.chapters.iter().filter(|c| c.kind == ChapterKind::AboutAuthor).count(), 2);
    }

    #[test]
    fn files_are_relative_to_the_project() {
        let dir = std::env::temp_dir().join(format!("manuce-coffret-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let second = dir.join("tome2.manuce");
        volume("Deux").save(&second).unwrap();
        let mut one = volume("Un");
        one.box_set = Some(BoxSet { volumes: vec![String::new(), second.to_string_lossy().into_owned()], ..set() });
        let first = dir.join("tome1.manuce");
        one.save(&first).unwrap();
        assert!(std::fs::read_to_string(&first).unwrap().contains("\"tome2.manuce\""));
        assert_eq!(box_set_book(&Book::load(&first).unwrap()).unwrap().volumes, 2);
        std::fs::remove_file(&second).unwrap();
        let error = box_set_book(&Book::load(&first).unwrap()).unwrap_err().to_string();
        assert!(error.contains("tome2.manuce"), "{error}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
