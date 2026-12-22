//! Réimport d'un manuscrit modifié.
//!
//! Principe : **le manuscrit reste la référence pour le texte, Manuce pour
//! tout le reste.** Après un réimport, on garde :
//! - les métadonnées, les réglages et l'identifiant du livre ;
//! - pour chaque section retrouvée : son type (dédicace, remerciements…), sa
//!   numérotation, son sous-titre, et son titre s'il a été renommé dans Manuce ;
//! - les sections créées dans Manuce (bouton +), à leur place ;
//! - les coupes et fusions faites dans Manuce, réappliquées au nouveau texte.
//!
//! Pour cela, chaque section importée garde une [`Origin`] : son titre et le
//! début de son texte tels qu'importés (pour la retrouver), et une empreinte
//! du texte (pour savoir s'il a été corrigé dans Manuce, et prévenir avant de
//! remplacer ces corrections par la version du manuscrit).
//!
//! L'empreinte et le début de texte sont aussi calculés par l'application
//! (app/src/origin.ts) lors des coupes et fusions : les deux implémentations
//! doivent rester identiques (un test vérifie une valeur de référence).

use std::collections::{HashMap, HashSet};
use std::path::Path;

use serde::Serialize;

use crate::Error;
use crate::import::structure::{classify_title, fold};
use crate::model::{Align, Block, Book, Chapter, ChapterKind, Inline, Origin, Picture, Signature, plain_text};

// --- Empreintes et signatures ----------------------------------------------------

pub(crate) fn fnv1a32(bytes: &[u8]) -> String {
    let mut h: u32 = 0x811c_9dc5;
    for b in bytes {
        h ^= u32::from(*b);
        h = h.wrapping_mul(0x0100_0193);
    }
    format!("{h:08x}")
}

fn push_inlines(s: &mut String, inlines: &[Inline]) {
    let mut flags = 0u8;
    for inline in inlines {
        match inline {
            Inline::Break => s.push('\n'),
            // Le texte de la note compte : la corriger, c'est corriger la section.
            Inline::Note { inlines } => {
                s.push('\u{5}');
                push_inlines(s, inlines);
                s.push('\u{6}');
            }
            Inline::Text { text, italic, bold, small_caps, .. } => {
                if text.is_empty() {
                    continue;
                }
                let f = u8::from(*italic) | (u8::from(*bold) << 1) | (u8::from(*small_caps) << 2);
                if f != flags {
                    s.push('\u{1}');
                    s.push(char::from(b'0' + f));
                    flags = f;
                }
                s.push_str(text);
            }
        }
    }
}

/// Empreinte du texte et de sa mise en forme (italique, alignement…).
pub fn fingerprint(blocks: &[Block]) -> String {
    let mut s = String::new();
    for (i, block) in blocks.iter().enumerate() {
        if i > 0 {
            s.push_str("\n\n");
        }
        match block {
            Block::SceneBreak => s.push_str("* * *"),
            // Ce qui vient du manuscrit : l'image elle-même et sa légende. Pas le
            // chemin, qui change quand l'image est rangée à côté du projet, ni ce
            // qui se règle dans Manuce (largeur, page entière, description).
            Block::Image(p) => {
                s.push('\u{7}');
                s.push_str(p.digest.as_deref().unwrap_or_default());
                s.push('|');
                s.push_str(p.caption.as_deref().unwrap_or_default());
            }
            Block::Paragraph { inlines, align } => {
                match align {
                    Align::Justify => {}
                    Align::Left => s.push_str("\u{2}left"),
                    Align::Center => s.push_str("\u{2}center"),
                    Align::Right => s.push_str("\u{2}right"),
                }
                push_inlines(&mut s, inlines);
            }
            Block::Heading { level, inlines } => {
                s.push('\u{3}');
                s.push_str(&level.to_string());
                push_inlines(&mut s, inlines);
            }
            Block::Quote { inlines } => {
                s.push('\u{4}');
                push_inlines(&mut s, inlines);
            }
        }
    }
    fnv1a32(s.as_bytes())
}

/// Les 60 premiers caractères du texte, espaces normalisées.
pub fn start_of(blocks: &[Block]) -> String {
    blocks
        .iter()
        .filter_map(Block::inlines)
        .map(|i| plain_text(i).split_whitespace().collect::<Vec<_>>().join(" "))
        .find(|t| !t.is_empty())
        .map(|t| t.chars().take(60).collect())
        .unwrap_or_default()
}

/// Enregistre l'origine d'une section qui vient d'être importée.
pub fn stamp_origin(ch: &mut Chapter) {
    ch.origin = Some(Origin {
        signature: Signature { title: ch.title.clone(), start: start_of(&ch.blocks) },
        fingerprint: Some(fingerprint(&ch.blocks)),
        split: false,
        absorbed: Vec::new(),
    });
}

pub fn stamp_origins(book: &mut Book) {
    book.chapters.iter_mut().for_each(stamp_origin);
}

/// Date de modification d'un fichier, en millisecondes depuis 1970.
pub fn file_modified_ms(path: &Path) -> Option<i64> {
    let modified = std::fs::metadata(path).ok()?.modified().ok()?;
    let ms = modified.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis();
    i64::try_from(ms).ok()
}

// --- Rapport -------------------------------------------------------------------------

/// Ce que le réimport va changer, pour le montrer à l'auteur avant d'appliquer.
#[derive(Debug, Clone, Serialize, Default, PartialEq)]
pub struct ReimportReport {
    /// Sections dont le texte change.
    pub updated: Vec<String>,
    /// Nombre de sections inchangées.
    pub unchanged: usize,
    /// Sections nouvelles dans le manuscrit.
    pub added: Vec<String>,
    /// Sections qui ont disparu du manuscrit.
    pub removed: Vec<String>,
    /// Sections corrigées dans Manuce dont les corrections seront remplacées.
    pub manuce_edits_lost: Vec<String>,
    /// Titres renommés dans Manuce, conservés.
    pub kept_titles: Vec<String>,
    /// Coupes faites dans Manuce qu'on n'a pas pu refaire (paragraphe introuvable).
    pub splits_lost: Vec<String>,
}

fn label(ch: &Chapter) -> String {
    if let Some(t) = ch.title.as_deref().filter(|t| !t.trim().is_empty()) {
        return t.to_string();
    }
    let start = start_of(&ch.blocks);
    if start.is_empty() {
        crate::tr!("(section vide)")
    } else {
        crate::tr!("« {text}… »", text = start.chars().take(32).collect::<String>())
    }
}

// --- Appariement ---------------------------------------------------------------------

fn norm(s: &str) -> String {
    fold(s).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// 3 : titre et début identiques ; 2 : l'un des deux ; 0 : rien.
fn sig_score(a: &Signature, b: &Signature) -> u32 {
    let title = matches!((&a.title, &b.title), (Some(x), Some(y)) if norm(x) == norm(y));
    let start = !a.start.is_empty() && norm(&a.start) == norm(&b.start);
    match (title, start) {
        (true, true) => 3,
        (true, false) | (false, true) => 2,
        _ => 0,
    }
}

fn is_anchor(ch: &Chapter) -> bool {
    ch.origin.as_ref().is_some_and(|o| !o.split)
}

fn is_split(ch: &Chapter) -> bool {
    ch.origin.as_ref().is_some_and(|o| o.split)
}

fn ensure_unique_ids(chapters: &mut [Chapter]) {
    let mut all: HashSet<String> = chapters.iter().map(|c| c.id.clone()).collect();
    let mut seen = HashSet::new();
    let mut n = 1;
    for ch in chapters.iter_mut() {
        if ch.id.is_empty() || !seen.insert(ch.id.clone()) {
            while all.contains(&format!("ch-{n:03}")) {
                n += 1;
            }
            ch.id = format!("ch-{n:03}");
            all.insert(ch.id.clone());
            seen.insert(ch.id.clone());
        }
    }
}

struct Entry {
    chapter: Chapter,
    /// Section de l'ancien projet dont celle-ci prend la suite.
    old: Option<usize>,
}

/// Largeur, page entière, description et légende réglées dans Manuce : on les
/// rend aux images du manuscrit, reconnues à leur empreinte (dans l'ordre, si
/// la même image sert plusieurs fois).
fn keep_picture_settings<'a>(old: &Book, blocks: impl Iterator<Item = &'a mut Block>) {
    let mut known: Vec<&Picture> = old
        .chapters
        .iter()
        .flat_map(|c| &c.blocks)
        .filter_map(|b| if let Block::Image(p) = b { Some(p) } else { None })
        .filter(|p| p.digest.is_some())
        .collect();
    for block in blocks {
        let Block::Image(p) = block else { continue };
        let Some(k) = known.iter().position(|o| o.digest == p.digest) else { continue };
        let o = known.remove(k);
        p.width = o.width;
        p.full_page = o.full_page;
        p.alt = o.alt.clone().or(p.alt.take());
        p.caption = p.caption.take().or_else(|| o.caption.clone());
        if Path::new(&o.path).is_file() {
            p.path.clone_from(&o.path);
        }
    }
}

/// Fusionne une nouvelle importation (`fresh`) dans le projet existant.
pub fn reimport(old: &Book, mut fresh: Book) -> (Book, ReimportReport) {
    // Projet enregistré avant que Manuce ne retienne l'origine des sections :
    // on considère que toutes ses sections viennent du manuscrit (sans pouvoir
    // détecter les corrections faites dans Manuce).
    let legacy;
    let old = if !old.chapters.is_empty() && old.chapters.iter().all(|c| c.origin.is_none()) {
        let mut book = old.clone();
        for ch in book.chapters.iter_mut() {
            ch.origin = Some(Origin {
                signature: Signature { title: ch.title.clone(), start: start_of(&ch.blocks) },
                fingerprint: None,
                ..Origin::default()
            });
        }
        legacy = book;
        &legacy
    } else {
        old
    };
    stamp_origins(&mut fresh);
    let fresh_meta = fresh.metadata.clone();
    let fresh_source = fresh.source.clone();
    let fresh_chapters = std::mem::take(&mut fresh.chapters);
    let mut report = ReimportReport::default();

    let fsig: Vec<Signature> =
        fresh_chapters.iter().map(|c| c.origin.as_ref().map(|o| o.signature.clone()).unwrap_or_default()).collect();
    let osig = |j: usize| &old.chapters[j].origin.as_ref().expect("section importée").signature;
    let anchors: Vec<usize> = (0..old.chapters.len()).filter(|&j| is_anchor(&old.chapters[j])).collect();
    let n = fresh_chapters.len();
    let m = anchors.len();

    // 1. Appariement qui respecte l'ordre (plus longue sous-suite commune pondérée).
    let score = |i: usize, k: usize| {
        let s = sig_score(&fsig[i], osig(anchors[k]));
        if s >= 2 { s } else { 0 }
    };
    let mut dp = vec![vec![0u32; m + 1]; n + 1];
    for i in 1..=n {
        for k in 1..=m {
            let mut best = dp[i - 1][k].max(dp[i][k - 1]);
            let s = score(i - 1, k - 1);
            if s > 0 {
                best = best.max(dp[i - 1][k - 1] + s);
            }
            dp[i][k] = best;
        }
    }
    let mut matched: Vec<Option<usize>> = vec![None; n];
    let (mut i, mut k) = (n, m);
    while i > 0 && k > 0 {
        let s = score(i - 1, k - 1);
        if s > 0 && dp[i][k] == dp[i - 1][k - 1] + s {
            matched[i - 1] = Some(anchors[k - 1]);
            i -= 1;
            k -= 1;
        } else if dp[i - 1][k] >= dp[i][k - 1] {
            i -= 1;
        } else {
            k -= 1;
        }
    }

    // 2. Sections fusionnées dans Manuce : on les refusionne.
    let mut absorbed_into: Vec<Option<usize>> = vec![None; n];
    for i in 1..n {
        if matched[i].is_some() {
            continue;
        }
        if let Some(host) = matched[i - 1].or(absorbed_into[i - 1]) {
            let origin = old.chapters[host].origin.as_ref().expect("section importée");
            if origin.absorbed.iter().any(|a| sig_score(a, &fsig[i]) >= 2) {
                absorbed_into[i] = Some(host);
            }
        }
    }

    // 3. Entre deux sections retrouvées, autant de sections non retrouvées de
    //    part et d'autre : on les apparie dans l'ordre (texte modifié au début).
    let mut bounds: Vec<(isize, isize)> = vec![(-1, -1)];
    bounds.extend(matched.iter().enumerate().filter_map(|(i, j)| j.map(|j| (i as isize, j as isize))));
    bounds.push((n as isize, old.chapters.len() as isize));
    let taken: HashSet<usize> = matched.iter().flatten().copied().collect();
    for w in bounds.windows(2) {
        let ((i0, j0), (i1, j1)) = (w[0], w[1]);
        let fgap: Vec<usize> = ((i0 + 1)..i1)
            .map(|x| x as usize)
            .filter(|&x| matched[x].is_none() && absorbed_into[x].is_none())
            .collect();
        let ogap: Vec<usize> = anchors
            .iter()
            .copied()
            .filter(|&j| (j as isize) > j0 && (j as isize) < j1 && !taken.contains(&j))
            .collect();
        if !fgap.is_empty() && fgap.len() == ogap.len() {
            for (x, j) in fgap.into_iter().zip(ogap) {
                matched[x] = Some(j);
            }
        }
    }

    // 4. Nouvelles sections, avec les réglages des anciennes.
    let mut entries: Vec<Entry> = Vec::new();
    for (i, mut ch) in fresh_chapters.into_iter().enumerate() {
        if absorbed_into[i].is_some()
            && let Some(last) = entries.last_mut()
        {
            // Même jonction que la fusion dans l'application : le titre devient un paragraphe.
            for t in [&ch.title, &ch.subtitle].into_iter().flatten() {
                last.chapter.blocks.push(Block::paragraph(t.clone()));
            }
            last.chapter.blocks.extend(ch.blocks);
            continue;
        }
        if let Some(j) = matched[i] {
            let o = &old.chapters[j];
            let oo = o.origin.as_ref().expect("section importée");
            ch.id = o.id.clone();
            // Projet d'avant Manuce 0.6, qui prenait « Première partie » pour un titre de
            // chapitre : la section devient une vraie partie.
            let was_part_title = o.kind == ChapterKind::Chapter
                && o.title == oo.signature.title
                && o.title.as_deref().is_some_and(|t| classify_title(t).kind == ChapterKind::Part);
            if !(was_part_title && ch.kind == ChapterKind::Part) {
                ch.kind = o.kind;
                ch.numbered = o.numbered;
            }
            if o.subtitle.is_some() {
                ch.subtitle = o.subtitle.clone();
            }
            if o.title != oo.signature.title {
                ch.title = o.title.clone();
                report.kept_titles.push(label(o));
            }
            if let Some(origin) = ch.origin.as_mut() {
                origin.absorbed = oo.absorbed.clone();
            }
        } else {
            // Nouvel identifiant attribué plus bas : les sections retrouvées gardent le leur.
            ch.id.clear();
        }
        entries.push(Entry { chapter: ch, old: matched[i] });
    }

    // 5. Coupes faites dans Manuce : on recoupe au même paragraphe.
    let mut out: Vec<Entry> = Vec::new();
    for entry in entries {
        let Some(j) = entry.old else {
            out.push(entry);
            continue;
        };
        let splits: Vec<usize> = (j + 1..old.chapters.len())
            .take_while(|&s| !is_anchor(&old.chapters[s]))
            .filter(|&s| is_split(&old.chapters[s]))
            .collect();
        out.push(entry);
        for s in splits {
            let piece = &old.chapters[s];
            let target = norm(&osig(s).start);
            let last = out.last_mut().expect("entrée précédente");
            let at = last
                .chapter
                .blocks
                .iter()
                .enumerate()
                .skip(1)
                .find(|(_, b)| !target.is_empty() && norm(&start_of(std::slice::from_ref(b))) == target)
                .map(|(k, _)| k);
            match at {
                Some(k) => {
                    let tail = last.chapter.blocks.split_off(k);
                    let mut chapter = piece.clone();
                    chapter.blocks = tail;
                    out.push(Entry { chapter, old: Some(s) });
                }
                None => report.splits_lost.push(label(piece)),
            }
        }
    }

    // Les images retrouvées gardent ce qui a été réglé dans Manuce.
    keep_picture_settings(old, out.iter_mut().flat_map(|e| e.chapter.blocks.iter_mut()));

    // 6. Rapport, et nouvelles empreintes (la version du manuscrit devient la référence).
    let used: HashSet<usize> = out.iter().filter_map(|e| e.old).collect();
    for entry in out.iter_mut() {
        let blocks = &entry.chapter.blocks;
        match entry.old {
            Some(j) => {
                let o = &old.chapters[j];
                let had = fingerprint(&o.blocks);
                if had == fingerprint(blocks) {
                    report.unchanged += 1;
                } else {
                    report.updated.push(label(&entry.chapter));
                    if o.origin.as_ref().and_then(|x| x.fingerprint.as_ref()).is_some_and(|fp| *fp != had) {
                        report.manuce_edits_lost.push(label(o));
                    }
                }
            }
            None => report.added.push(label(&entry.chapter)),
        }
        if let Some(origin) = entry.chapter.origin.as_mut() {
            origin.signature.start = start_of(blocks);
            origin.fingerprint = Some(fingerprint(blocks));
        }
    }
    for &j in &anchors {
        if !used.contains(&j) {
            report.removed.push(label(&old.chapters[j]));
        }
    }

    // 7. Sections créées dans Manuce : on les replace après leur voisine d'avant.
    let position: HashMap<usize, usize> = out.iter().enumerate().filter_map(|(r, e)| e.old.map(|j| (j, r))).collect();
    let mut keyed: Vec<((usize, usize, usize), Chapter)> =
        out.into_iter().enumerate().map(|(r, e)| ((r + 1, 0, 0), e.chapter)).collect();
    for (r, ch) in old.chapters.iter().enumerate().filter(|(_, c)| c.origin.is_none()) {
        let after = (0..r).rev().find_map(|p| position.get(&p)).map_or(0, |pos| pos + 1);
        keyed.push(((after, 1, r), ch.clone()));
    }
    keyed.sort_by_key(|(key, _)| *key);

    let mut book = old.clone();
    book.chapters = keyed.into_iter().map(|(_, c)| c).collect();
    ensure_unique_ids(&mut book.chapters);
    let meta = &mut book.metadata;
    if meta.title.trim().is_empty() {
        meta.title = fresh_meta.title;
    }
    if meta.author.trim().is_empty() {
        meta.author = fresh_meta.author;
    }
    if meta.subtitle.is_none() {
        meta.subtitle = fresh_meta.subtitle;
    }
    book.source = fresh_source.or(book.source);
    (book, report)
}

/// Réimporte le manuscrit `path` dans le projet `old`.
pub fn reimport_file(old: &Book, path: impl AsRef<Path>) -> Result<(Book, ReimportReport), Error> {
    let fresh = crate::import::import_file(path)?;
    Ok(reimport(old, fresh))
}

/// État du manuscrit d'origine d'un projet.
#[derive(Debug, Clone, Serialize)]
pub struct SourceStatus {
    pub path: String,
    pub exists: bool,
    /// Le fichier a été modifié depuis le dernier import.
    pub changed: bool,
    /// Date de modification actuelle du fichier.
    pub modified_ms: Option<i64>,
}

pub fn source_status(book: &Book) -> Option<SourceStatus> {
    let source = book.source.as_ref()?;
    let path = Path::new(&source.path);
    let exists = path.is_file();
    let modified_ms = if exists { file_modified_ms(path) } else { None };
    let changed = exists && modified_ms != source.modified_ms;
    Some(SourceStatus { path: source.path.clone(), exists, changed, modified_ms })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::markdown::import_markdown;
    use crate::model::ChapterKind;

    const MD: &str = "---\ntitre: Livre\n---\n\
        # Départ\n\nPremier paragraphe du un.\n\nSecond paragraphe du un.\n\nTroisième paragraphe du un.\n\n\
        # Rencontre\n\nTexte du deux.\n\n\
        # Orage\n\nTexte du trois.\n\n\
        # Retour\n\nTexte du quatre.\n";

    fn imp(md: &str) -> Book {
        let mut b = import_markdown(md).unwrap();
        stamp_origins(&mut b);
        b
    }

    fn titles(b: &Book) -> Vec<String> {
        b.chapters.iter().map(label).collect()
    }

    /// Reproduit la coupe faite par l'application (app/src/main.ts).
    fn split(book: &mut Book, chapter: usize, at: usize, title: &str) {
        let ch = book.chapters[chapter].clone();
        let (before, after) = (ch.blocks[..at].to_vec(), ch.blocks[at..].to_vec());
        let mut first = ch.clone();
        first.origin.as_mut().unwrap().fingerprint = Some(fingerprint(&before));
        first.blocks = before;
        let second = Chapter {
            id: "ch-split".into(),
            kind: ChapterKind::Chapter,
            title: Some(title.into()),
            subtitle: None,
            numbered: true,
            origin: Some(Origin {
                signature: Signature { title: None, start: start_of(&after) },
                fingerprint: Some(fingerprint(&after)),
                split: true,
                absorbed: vec![],
            }),
            blocks: after,
        };
        book.chapters.splice(chapter..=chapter, [first, second]);
    }

    /// Reproduit la fusion faite par l'application.
    fn merge(book: &mut Book, chapter: usize) {
        let a = book.chapters[chapter].clone();
        let b = book.chapters.remove(chapter + 1);
        let mut blocks = a.blocks.clone();
        blocks.extend([&b.title, &b.subtitle].into_iter().flatten().map(|t| Block::paragraph(t.clone())));
        blocks.extend(b.blocks.clone());
        let mut merged = a;
        let origin = merged.origin.as_mut().unwrap();
        origin.absorbed.push(b.origin.as_ref().unwrap().signature.clone());
        origin.fingerprint = Some(fingerprint(&blocks));
        merged.blocks = blocks;
        book.chapters[chapter] = merged;
    }

    #[test]
    fn fingerprint_reference_value() {
        // Valeur partagée avec app/src/origin.ts : ne pas changer l'une sans l'autre.
        let blocks = vec![
            Block::Paragraph {
                inlines: vec![
                    Inline::text("Il était "),
                    Inline::italic("une fois"),
                    Inline::Break,
                    Inline::text("là."),
                ],
                align: Align::Center,
            },
            Block::SceneBreak,
            Block::Heading { level: 2, inlines: vec![Inline::text("Intertitre")] },
            Block::Quote { inlines: vec![Inline::styled("Fin", false, true, true)] },
        ];
        assert_eq!(fingerprint(&blocks), "cf28516d");
        assert_eq!(start_of(&blocks), "Il était une fois là.");
    }

    #[test]
    fn unchanged_manuscript_keeps_everything() {
        let mut old = imp(MD);
        old.settings.theme = "moderne".into();
        old.metadata.author = "Camille".into();
        old.chapters[3].kind = ChapterKind::Acknowledgments;
        old.chapters[0].title = Some("Le début".into());
        let (book, report) = reimport(&old, imp(MD));
        assert_eq!(book.settings.theme, "moderne");
        assert_eq!(book.metadata.author, "Camille");
        assert_eq!(book.metadata.identifier, old.metadata.identifier);
        assert_eq!(book.chapters.len(), 4);
        assert_eq!(book.chapters[3].kind, ChapterKind::Acknowledgments);
        assert_eq!(book.chapters[0].title.as_deref(), Some("Le début"));
        assert_eq!(report.unchanged, 4);
        assert_eq!(report.kept_titles, vec!["Le début"]);
        assert!(report.updated.is_empty() && report.manuce_edits_lost.is_empty());
        // Les identifiants ne bougent pas (noms de fichiers stables dans l'EPUB).
        assert_eq!(
            book.chapters.iter().map(|c| &c.id).collect::<Vec<_>>(),
            old.chapters.iter().map(|c| &c.id).collect::<Vec<_>>()
        );
    }

    #[test]
    fn word_changes_are_reported() {
        let old = imp(MD);
        let (book, report) = reimport(&old, imp(&MD.replace("Texte du deux.", "Texte du deux, réécrit.")));
        assert_eq!(report.updated, vec!["Rencontre"]);
        assert_eq!(report.unchanged, 3);
        assert!(report.manuce_edits_lost.is_empty());
        assert_eq!(book.chapters[1].blocks[0].plain_text(), "Texte du deux, réécrit.");
    }

    #[test]
    fn manuce_corrections_are_flagged_before_being_replaced() {
        let mut old = imp(MD);
        old.chapters[2].blocks = vec![Block::paragraph("Texte du trois, corrigé dans Manuce.")];
        let (book, report) = reimport(&old, imp(MD));
        assert_eq!(report.manuce_edits_lost, vec!["Orage"]);
        assert_eq!(book.chapters[2].blocks[0].plain_text(), "Texte du trois.");
    }

    #[test]
    fn added_removed_and_manuce_sections() {
        let mut old = imp(MD);
        old.chapters.insert(
            1,
            Chapter {
                id: "ch-manuce".into(),
                kind: ChapterKind::Chapter,
                title: Some("Interlude Manuce".into()),
                subtitle: None,
                numbered: false,
                blocks: vec![Block::paragraph("Écrit dans Manuce.")],
                origin: None,
            },
        );
        let md = MD.replace("# Rencontre\n\nTexte du deux.\n\n", "") + "\n# Final\n\nTexte du cinq.\n";
        let (book, report) = reimport(&old, imp(&md));
        assert_eq!(titles(&book), vec!["Départ", "Interlude Manuce", "Orage", "Retour", "Final"]);
        assert_eq!(report.added, vec!["Final"]);
        assert_eq!(report.removed, vec!["Rencontre"]);
        let ids: HashSet<_> = book.chapters.iter().map(|c| c.id.clone()).collect();
        assert_eq!(ids.len(), book.chapters.len());
        // Les sections retrouvées gardent leur identifiant.
        assert_eq!(book.chapters[2].id, old.chapters[3].id);
        assert_eq!(book.chapters[3].id, old.chapters[4].id);
    }

    #[test]
    fn manuce_splits_are_reapplied() {
        let mut old = imp(MD);
        split(&mut old, 0, 1, "Suite du un");
        let md = MD.replace("Troisième paragraphe du un.", "Troisième paragraphe du un, retouché dans Word.");
        let (book, report) = reimport(&old, imp(&md));
        assert_eq!(titles(&book), vec!["Départ", "Suite du un", "Rencontre", "Orage", "Retour"]);
        assert_eq!(book.chapters[0].blocks.len(), 1);
        assert_eq!(book.chapters[1].blocks[1].plain_text(), "Troisième paragraphe du un, retouché dans Word.");
        assert!(book.chapters[1].origin.as_ref().unwrap().split);
        assert!(report.splits_lost.is_empty());
        assert_eq!(report.updated, vec!["Suite du un"]);
    }

    #[test]
    fn manuce_merges_are_reapplied() {
        let mut old = imp(MD);
        merge(&mut old, 1); // Rencontre + Orage
        let (book, report) = reimport(&old, imp(MD));
        assert_eq!(titles(&book), vec!["Départ", "Rencontre", "Retour"]);
        assert_eq!(report.unchanged, 3);
        assert!(report.added.is_empty() && report.removed.is_empty());
    }

    #[test]
    fn projects_saved_without_origins_are_not_duplicated() {
        let mut old = imp(MD);
        for ch in old.chapters.iter_mut() {
            ch.origin = None;
        }
        old.chapters[1].kind = ChapterKind::Acknowledgments;
        let (book, report) = reimport(&old, imp(MD));
        assert_eq!(book.chapters.len(), 4);
        assert_eq!(book.chapters[1].kind, ChapterKind::Acknowledgments);
        assert!(report.added.is_empty() && report.removed.is_empty());
        assert!(book.chapters.iter().all(|c| c.origin.is_some()));
    }

    #[test]
    fn untitled_chapter_with_new_opening_is_still_recognised() {
        let md = "# Chapitre 1\n\nOuverture d'origine.\n\n# Chapitre 2\n\nAutre texte.\n";
        let mut old = imp(md);
        old.chapters[0].subtitle = Some("Sous-titre Manuce".into());
        let (book, report) = reimport(&old, imp(&md.replace("Ouverture d'origine.", "Nouvelle ouverture.")));
        assert_eq!(book.chapters.len(), 2);
        assert_eq!(book.chapters[0].subtitle.as_deref(), Some("Sous-titre Manuce"));
        assert_eq!(book.chapters[0].id, old.chapters[0].id);
        assert_eq!(report.updated.len(), 1);
        assert!(report.added.is_empty());
    }

    #[test]
    fn fingerprint_with_notes() {
        // Même valeur dans app/src/origin.ts.
        let blocks = vec![Block::Paragraph {
            inlines: vec![
                Inline::text("Il partit"),
                Inline::Note { inlines: vec![Inline::italic("Vers le nord"), Inline::Break, Inline::text("Loin.")] },
                Inline::text(" au matin."),
            ],
            align: Align::Justify,
        }];
        assert_eq!(fingerprint(&blocks), "5a49443f");
        assert_eq!(start_of(&blocks), "Il partit\u{FFFC} au matin.");
    }

    #[test]
    fn fingerprint_with_pictures() {
        // Même valeur dans app/src/origin.ts. La largeur, la description et le chemin ne comptent pas.
        let mut p = Picture::new("a/carte.png");
        p.digest = Some("a5c84020".into());
        p.caption = Some("L'île".into());
        let before = fingerprint(&[Block::paragraph("Fin."), Block::Image(p.clone())]);
        p.path = "b/autre.png".into();
        p.width = 50;
        p.alt = Some("Une île".into());
        assert_eq!(fingerprint(&[Block::paragraph("Fin."), Block::Image(p)]), before);
        assert_eq!(before, "aaeeb78d");
    }
}
