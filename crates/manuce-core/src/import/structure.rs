//! Construction du livre à partir d'une suite de paragraphes bruts.
//!
//! Partagé par les importeurs Word et Markdown : détection des chapitres,
//! des sauts de scène, des pages spéciales (dédicace, remerciements…) et
//! nettoyage des espaces.

use crate::export::prepare::PART_NUMBERS;
use crate::model::{
    Align, Block, Book, Chapter, ChapterKind, FORMAT_VERSION, Inline, Metadata, Picture, Settings, normalize_inlines,
    plain_text,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RawKind {
    Title,
    Subtitle,
    Heading(u8),
    Normal,
    Quote,
    /// Légende : rattachée à l'image qui précède.
    Caption,
}

#[derive(Debug, Clone)]
pub(crate) struct RawPara {
    pub kind: RawKind,
    pub align: Align,
    pub inlines: Vec<Inline>,
    /// Saut de scène explicite (ligne horizontale en Markdown).
    pub scene_break: bool,
    /// Image seule (le paragraphe n'a alors pas de texte).
    pub image: Option<Picture>,
}

impl RawPara {
    pub fn new(kind: RawKind, inlines: Vec<Inline>) -> RawPara {
        RawPara { kind, align: Align::Justify, inlines, scene_break: false, image: None }
    }

    pub fn scene_break() -> RawPara {
        RawPara { scene_break: true, ..RawPara::new(RawKind::Normal, Vec::new()) }
    }

    pub fn image(picture: Picture) -> RawPara {
        RawPara { image: Some(picture), ..RawPara::new(RawKind::Normal, Vec::new()) }
    }
}

/// Nettoie les espaces : tabulations, espaces multiples, espaces en début et fin.
pub(crate) fn clean_inlines(inlines: Vec<Inline>) -> Vec<Inline> {
    let mut out = Vec::with_capacity(inlines.len());
    let mut prev_space = true; // en début de paragraphe, on supprime les espaces
    for inline in inlines {
        match inline {
            Inline::Text { text, italic, bold, small_caps, lead, link } => {
                let mut cleaned = String::with_capacity(text.len());
                for c in text.chars() {
                    let c = if c == '\t' || c == '\r' || c == '\n' { ' ' } else { c };
                    if c == ' ' {
                        if prev_space {
                            continue;
                        }
                        prev_space = true;
                    } else {
                        prev_space = false;
                    }
                    cleaned.push(c);
                }
                out.push(Inline::Text { text: cleaned, italic, bold, small_caps, lead, link });
            }
            // Une note garde sa place ; son texte est nettoyé à part.
            Inline::Note { inlines } => {
                out.push(Inline::Note { inlines: clean_inlines(inlines) });
                prev_space = false;
            }
            Inline::Break => {
                // Une espace juste avant un retour à la ligne est inutile.
                if let Some(Inline::Text { text, .. }) = out.last_mut() {
                    while text.ends_with(' ') {
                        text.pop();
                    }
                }
                out.push(Inline::Break);
                prev_space = true;
            }
        }
    }
    // Espaces finales.
    for inline in out.iter_mut().rev() {
        match inline {
            Inline::Text { text, .. } => {
                while text.ends_with(' ') {
                    text.pop();
                }
                if !text.is_empty() {
                    break;
                }
            }
            Inline::Note { .. } => break,
            Inline::Break => {}
        }
    }
    let mut out = normalize_inlines(out);
    while matches!(out.first(), Some(Inline::Break)) {
        out.remove(0);
    }
    while matches!(out.last(), Some(Inline::Break)) {
        out.pop();
    }
    out
}

/// Ramène un caractère à sa forme minuscule sans accent (correspondance 1 pour 1).
fn fold_char(c: char) -> char {
    let c = c.to_lowercase().next().unwrap_or(c);
    match c {
        'à' | 'â' | 'ä' | 'á' | 'ã' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'î' | 'ï' | 'í' | 'ì' => 'i',
        'ô' | 'ö' | 'ó' | 'ò' | 'õ' => 'o',
        'ù' | 'û' | 'ü' | 'ú' => 'u',
        'ç' => 'c',
        'ñ' => 'n',
        '’' | '‘' | 'ʼ' => '\'',
        '\u{A0}' | '\u{202F}' => ' ',
        _ => c,
    }
}

pub(crate) fn fold(s: &str) -> String {
    s.chars().map(fold_char).collect()
}

/// Le texte ressemble-t-il à un séparateur de scène (`***`, `#`, `~`, `⁂`…) ?
pub(crate) fn is_scene_break_text(text: &str) -> bool {
    let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    !compact.is_empty()
        && compact.chars().count() <= 15
        && compact.chars().all(|c| {
            matches!(c, '*' | '#' | '~' | '⁂' | '•' | '·' | '-' | '–' | '—' | '_' | '=' | '+' | '❦' | '§' | '◊' | 'o')
        })
        && !compact.chars().all(|c| c == 'o')
}

const CHAPTER_WORDS: &[&str] = &["chapitre", "chapter", "kapitel", "capitulo", "capitolo", "chap."];

const NUMBER_WORDS: &[&str] = &[
    "premier",
    "un",
    "une",
    "deux",
    "trois",
    "quatre",
    "cinq",
    "six",
    "sept",
    "huit",
    "neuf",
    "dix",
    "onze",
    "douze",
    "treize",
    "quatorze",
    "quinze",
    "seize",
    "dix-sept",
    "dix-huit",
    "dix-neuf",
    "vingt",
    "first",
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
    "twenty",
];

fn is_number_token(token: &str) -> bool {
    let t = token.trim_end_matches(['.', ':', ')']);
    if t.is_empty() {
        return false;
    }
    t.chars().all(|c| c.is_ascii_digit())
        || (t.len() <= 8 && t.chars().all(|c| matches!(c, 'i' | 'v' | 'x' | 'l' | 'c' | 'd' | 'm')))
        || NUMBER_WORDS.contains(&t)
}

/// Si le titre commence par « Chapitre 12 », renvoie la suite éventuelle (« Le retour »).
fn strip_chapter_prefix(raw: &str) -> Option<Option<String>> {
    let folded = fold(raw);
    let chars: Vec<char> = raw.chars().collect();
    for word in CHAPTER_WORDS {
        if let Some(rest) = folded.strip_prefix(word) {
            let rest_trim = rest.trim_start();
            if rest_trim.len() == rest.len() && !word.ends_with('.') {
                continue; // « chapitres » ou « chapitrer » : pas un préfixe
            }
            let token: String = rest_trim.chars().take_while(|c| !c.is_whitespace()).collect();
            let token_clean = token.trim_end_matches(['.', ':', '-', '–', '—']);
            if !is_number_token(token_clean) {
                continue;
            }
            // Position (en caractères) de la fin du numéro dans le texte d'origine.
            let consumed = folded.chars().count() - rest_trim.chars().count() + token_clean.chars().count();
            let remainder: String = chars[consumed..].iter().collect();
            let remainder = remainder.trim_start_matches(|c: char| {
                c.is_whitespace() || matches!(c, '.' | ':' | '-' | '–' | '—' | '\u{A0}' | '\u{202F}')
            });
            let remainder = remainder.trim();
            return Some(if remainder.is_empty() { None } else { Some(remainder.to_string()) });
        }
    }
    None
}

/// Le titre répète-t-il le numéro que Manuce écrit déjà (« Chapitre 2 », « 2. Le
/// retour » pour le chapitre 2) ? Renvoie ce qui reste du titre une fois le
/// numéro retiré. Plus prudent que l'import, car l'auteur a choisi ce titre :
/// « Chapitre un jour » ou « 1984 » restent tels quels.
pub fn strip_repeated_number(kind: ChapterKind, number: u32, title: &str) -> Option<Option<String>> {
    let title = title.trim();
    let mark = |c: char| matches!(c, '.' | ':' | ')' | '-' | '–' | '—');
    // « 2 », « 2. », « 2 – Le retour »
    if let Some(rest) = title.strip_prefix(&number.to_string()) {
        let after = rest.trim_start().trim_start_matches(mark);
        if rest.is_empty()
            || (after.len() < rest.trim_start().len() && !after.starts_with(|c: char| !c.is_whitespace()))
        {
            let after = after.trim();
            return Some((!after.is_empty()).then(|| after.to_string()));
        }
    }
    match kind {
        ChapterKind::Part => strip_part_prefix(title),
        ChapterKind::Chapter => {
            let rest = strip_chapter_prefix(title)?;
            let mut words = title.split_whitespace().skip(1);
            let token = words.next().unwrap_or_default();
            // Un numéro en lettres doit être suivi d'une ponctuation, ou de rien.
            let clear = rest.is_none()
                || token.contains(|c: char| c.is_ascii_digit())
                || token.ends_with(mark)
                || words.next().is_some_and(|w| w.starts_with(mark));
            clear.then_some(rest)
        }
        _ => None,
    }
}

/// Si le titre annonce une partie (« Première partie », « Partie 2 : L'été »,
/// « Part One »), renvoie son titre éventuel. Après le numéro, on exige une
/// ponctuation : « Part two of the plan » est un titre ordinaire.
fn strip_part_prefix(raw: &str) -> Option<Option<String>> {
    // `fold` remplace caractère pour caractère : les positions restent valables.
    let folded = fold(raw);
    let mut words = Vec::new(); // (mot, fin en caractères)
    let mut word = String::new();
    let mut count = 0;
    for c in folded.chars() {
        if c.is_alphanumeric() {
            word.push(c);
        } else {
            if !word.is_empty() {
                words.push((std::mem::take(&mut word), count));
            }
            if words.len() == 2 || !c.is_whitespace() {
                break;
            }
        }
        count += 1;
    }
    if !word.is_empty() {
        words.push((word, count));
    }
    let [(a, _), (b, end)] = words.as_slice() else { return None };
    const NAMES: &[&str] = &["partie", "part", "teil", "parte"];
    let is_ordinal = |w: &str| {
        w == "second" || w == "seconde" || PART_NUMBERS.iter().any(|(_, numbers)| numbers.iter().any(|n| fold(n) == w))
    };
    let is_number = |w: &str| {
        w.chars().all(|c| c.is_ascii_digit())
            || w.chars().all(|c| matches!(c, 'i' | 'v' | 'x'))
            || NUMBER_WORDS.contains(&w)
    };
    let named = NAMES.contains(&a.as_str()) && (is_number(b) || is_ordinal(b));
    let ordinal = NAMES.contains(&b.as_str()) && is_ordinal(a);
    if !named && !ordinal {
        return None;
    }
    let rest: String = raw.chars().skip(*end).collect();
    let rest = rest.trim();
    if rest.is_empty() {
        return Some(None);
    }
    let title = rest.trim_start_matches([':', '.', '-', '–', '—', '|']);
    if title.len() == rest.len() {
        return None;
    }
    let title = title.trim();
    Some((!title.is_empty()).then(|| title.to_string()))
}

#[derive(Debug, PartialEq)]
pub(crate) struct TitleInfo {
    pub kind: ChapterKind,
    pub numbered: bool,
    pub title: Option<String>,
}

/// Déduit le rôle d'une section à partir de son titre.
pub(crate) fn classify_title(raw: &str) -> TitleInfo {
    let raw = raw.trim();
    let norm = fold(raw);
    let norm = norm.trim_end_matches(['.', ':']).trim();
    let is = |words: &[&str]| words.contains(&norm);
    let starts = |words: &[&str]| words.iter().any(|w| norm.starts_with(w));
    let keep = |kind| TitleInfo { kind, numbered: false, title: Some(raw.to_string()) };

    if is(&["dedicace", "dedication", "widmung", "dedicatoria", "dedica"]) {
        return TitleInfo { kind: ChapterKind::Dedication, numbered: false, title: None };
    }
    // Nom que l'export Word donne aux sections sans titre (une carte, par exemple).
    if is(&["sans titre", "untitled"]) {
        return TitleInfo { kind: ChapterKind::Chapter, numbered: false, title: None };
    }
    if is(&["epigraphe", "epigraph", "exergue"]) {
        return TitleInfo { kind: ChapterKind::Epigraph, numbered: false, title: None };
    }
    if is(&["avant-propos", "avant propos", "foreword", "vorwort"]) {
        return keep(ChapterKind::Foreword);
    }
    if is(&["preface", "prefacio", "prefazione"]) {
        return keep(ChapterKind::Preface);
    }
    if is(&["postface", "afterword", "nachwort"]) {
        return keep(ChapterKind::Afterword);
    }
    if is(&["remerciements", "acknowledgments", "acknowledgements", "danksagung", "agradecimientos", "ringraziamenti"])
    {
        return keep(ChapterKind::Acknowledgments);
    }
    if starts(&[
        "a propos de l'aut",
        "about the author",
        "l'auteur",
        "l'autrice",
        "l'auteure",
        "biographie",
        "uber den autor",
        "uber die autorin",
    ]) {
        return keep(ChapterKind::AboutAuthor);
    }
    if starts(&["du meme aut", "de la meme aut", "des memes aut", "also by", "chez le meme editeur"]) {
        return keep(ChapterKind::AlsoBy);
    }
    if is(&["prologue", "epilogue", "prolog", "epilog", "prologo", "epilogo", "introduction", "interlude"])
        || starts(&["prologue ", "epilogue ", "prologue:", "epilogue:"])
    {
        return keep(ChapterKind::Chapter);
    }
    if let Some(title) = strip_part_prefix(raw) {
        return TitleInfo { kind: ChapterKind::Part, numbered: true, title };
    }
    if let Some(rest) = strip_chapter_prefix(raw) {
        return TitleInfo { kind: ChapterKind::Chapter, numbered: true, title: rest };
    }
    if norm.chars().count() <= 6 && is_number_token(norm) {
        return TitleInfo { kind: ChapterKind::Chapter, numbered: true, title: None };
    }
    TitleInfo { kind: ChapterKind::Chapter, numbered: true, title: Some(raw.to_string()) }
}

/// Pour les manuscrits sans styles de titre : une ligne courte du type
/// « Chapitre 3 », « Prologue » ou « XII » commence un chapitre.
pub(crate) fn looks_like_chapter_title(text: &str) -> bool {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > 80 {
        return false;
    }
    if strip_chapter_prefix(text).is_some() {
        return true;
    }
    let info = classify_title(text);
    if info.kind != ChapterKind::Chapter || !info.numbered {
        return true; // dédicace, remerciements, prologue, épilogue…
    }
    // Numéro seul : « 12 » ou « XII » (mais pas « Un. », qui peut être une phrase).
    let bare = text.trim_end_matches(['.', ':']);
    (!bare.is_empty() && bare.len() <= 4 && bare.chars().all(|c| c.is_ascii_digit()))
        || (!bare.is_empty() && bare.len() <= 8 && bare.chars().all(|c| "IVXLCDM".contains(c)))
}

fn new_chapter(info: TitleInfo) -> Chapter {
    Chapter {
        id: String::new(),
        numbered: info.numbered && info.kind.can_be_numbered(),
        kind: info.kind,
        title: info.title,
        subtitle: None,
        blocks: Vec::new(),
        origin: None,
    }
}

/// Section sans titre ni numéro (texte ou images avant le premier chapitre).
fn untitled(blocks: Vec<Block>) -> Chapter {
    Chapter {
        id: String::new(),
        kind: ChapterKind::Chapter,
        title: None,
        subtitle: None,
        numbered: false,
        blocks,
        origin: None,
    }
}

fn finish_chapter(chapters: &mut Vec<Chapter>, mut chapter: Chapter) {
    while matches!(chapter.blocks.last(), Some(Block::SceneBreak)) {
        chapter.blocks.pop();
    }
    if chapter.blocks.is_empty() && chapter.title.is_none() && !chapter.numbered {
        return;
    }
    chapters.push(chapter);
}

/// Assemble le livre.
pub(crate) fn build_book(mut paras: Vec<RawPara>, mut metadata: Metadata) -> Book {
    for p in paras.iter_mut() {
        p.inlines = clean_inlines(std::mem::take(&mut p.inlines));
    }
    paras.retain(|p| p.scene_break || p.image.is_some() || !plain_text(&p.inlines).trim().is_empty());

    // Un manuscrit en parties range souvent les parties au niveau 1 et les chapitres
    // au niveau 2. Si le niveau 1 contient aussi des chapitres, le niveau 2 reste
    // celui des intertitres.
    let h1: Vec<TitleInfo> = paras
        .iter()
        .filter(|p| p.kind == RawKind::Heading(1))
        .map(|p| classify_title(&plain_text(&p.inlines).replace(crate::model::NOTE_MARK, "")))
        .collect();
    let parts_above_chapters = h1.iter().any(|t| t.kind == ChapterKind::Part)
        && !h1.iter().any(|t| t.kind == ChapterKind::Chapter && t.numbered);

    // Un unique titre de niveau 1 en tête, suivi de titres de niveau 2 : c'est le titre du livre.
    let h1_count = paras.iter().filter(|p| p.kind == RawKind::Heading(1)).count();
    let has_h2 = paras.iter().any(|p| p.kind == RawKind::Heading(2));
    if h1_count == 1
        && has_h2
        && !parts_above_chapters
        && let Some(first) = paras.iter_mut().find(|p| p.image.is_none())
        && first.kind == RawKind::Heading(1)
    {
        first.kind = RawKind::Title;
    }

    let has_level = |l: u8| paras.iter().any(|p| p.kind == RawKind::Heading(l));
    let chapter_level = if parts_above_chapters && has_level(2) {
        Some(2)
    } else if has_level(1) {
        Some(1)
    } else if has_level(2) {
        Some(2)
    } else if has_level(3) {
        Some(3)
    } else {
        None
    };

    let mut chapters: Vec<Chapter> = Vec::new();
    let mut current: Option<Chapter> = None;
    let mut title_taken = false;
    // Images placées avant le premier titre (couverture, carte) : elles ne
    // doivent pas empêcher de reconnaître le titre du livre.
    let mut opening: Vec<Block> = Vec::new();

    for p in paras {
        if let Some(picture) = p.image {
            match current.as_mut() {
                Some(ch) => ch.blocks.push(Block::Image(picture)),
                None => opening.push(Block::Image(picture)),
            }
            continue;
        }
        let text = plain_text(&p.inlines).replace(crate::model::NOTE_MARK, "").trim().to_string();
        let before_content = chapters.is_empty() && current.is_none();

        if p.scene_break || (p.kind == RawKind::Normal && is_scene_break_text(&text)) {
            if let Some(ch) = current.as_mut()
                && !ch.blocks.is_empty()
                && !matches!(ch.blocks.last(), Some(Block::SceneBreak))
            {
                ch.blocks.push(Block::SceneBreak);
            }
            continue;
        }

        if p.kind == RawKind::Caption {
            let last = current.as_mut().map_or(&mut opening, |ch| &mut ch.blocks).last_mut();
            if let Some(Block::Image(picture)) = last
                && picture.caption.is_none()
            {
                picture.caption = Some(text);
                continue;
            }
        }

        let starts_chapter = match p.kind {
            RawKind::Title if before_content && !title_taken => {
                metadata.title = text;
                title_taken = true;
                continue;
            }
            RawKind::Subtitle if before_content => {
                metadata.subtitle = Some(text);
                continue;
            }
            RawKind::Subtitle => {
                if let Some(ch) = current.as_mut()
                    && ch.blocks.is_empty()
                    && ch.subtitle.is_none()
                {
                    ch.subtitle = Some(text);
                    continue;
                }
                false
            }
            RawKind::Title => true,
            RawKind::Heading(l) => Some(l) == chapter_level || chapter_level.is_some_and(|cl| l < cl),
            RawKind::Normal => chapter_level.is_none() && looks_like_chapter_title(&text),
            RawKind::Quote | RawKind::Caption => false,
        };

        if starts_chapter {
            if let Some(ch) = current.take() {
                finish_chapter(&mut chapters, ch);
            } else if !opening.is_empty() {
                chapters.push(untitled(std::mem::take(&mut opening)));
            }
            current = Some(new_chapter(classify_title(&text)));
            continue;
        }

        let chapter = current.get_or_insert_with(|| untitled(std::mem::take(&mut opening)));
        let block = match p.kind {
            RawKind::Heading(l) => {
                let level = l.saturating_sub(chapter_level.unwrap_or(1)).saturating_add(1).max(2);
                Block::Heading { level, inlines: p.inlines }
            }
            RawKind::Quote => Block::Quote { inlines: p.inlines },
            _ => Block::Paragraph { inlines: p.inlines, align: p.align },
        };
        chapter.blocks.push(block);
    }
    if let Some(ch) = current.take() {
        finish_chapter(&mut chapters, ch);
    } else if !opening.is_empty() {
        chapters.push(untitled(opening));
    }

    let mut book = Book {
        format_version: FORMAT_VERSION,
        metadata,
        settings: Settings::default(),
        chapters,
        cover: Default::default(),
        source: None,
        store_links: Vec::new(),
        large_print: None,
        box_set: None,
    };
    book.renumber_ids();
    book
}

#[cfg(test)]
mod tests {
    use super::*;

    fn para(kind: RawKind, text: &str) -> RawPara {
        RawPara::new(kind, vec![Inline::text(text)])
    }

    #[test]
    fn chapter_prefix_is_stripped() {
        assert_eq!(
            classify_title("Chapitre 12 : Le retour"),
            TitleInfo { kind: ChapterKind::Chapter, numbered: true, title: Some("Le retour".into()) }
        );
        assert_eq!(
            classify_title("CHAPITRE XII"),
            TitleInfo { kind: ChapterKind::Chapter, numbered: true, title: None }
        );
        assert_eq!(
            classify_title("Chapter One — The Storm"),
            TitleInfo { kind: ChapterKind::Chapter, numbered: true, title: Some("The Storm".into()) }
        );
        assert_eq!(
            classify_title("Chapitres oubliés"),
            TitleInfo { kind: ChapterKind::Chapter, numbered: true, title: Some("Chapitres oubliés".into()) }
        );
    }

    #[test]
    fn special_sections_are_recognised() {
        assert_eq!(classify_title("Dédicace").kind, ChapterKind::Dedication);
        assert_eq!(classify_title("Remerciements").kind, ChapterKind::Acknowledgments);
        assert_eq!(classify_title("À propos de l’autrice").kind, ChapterKind::AboutAuthor);
        assert_eq!(classify_title("Du même auteur").kind, ChapterKind::AlsoBy);
        let prologue = classify_title("Prologue");
        assert_eq!(prologue.kind, ChapterKind::Chapter);
        assert!(!prologue.numbered);
    }

    #[test]
    fn parts_are_recognised() {
        let part = |title: Option<&str>| TitleInfo {
            kind: ChapterKind::Part,
            numbered: true,
            title: title.map(str::to_string),
        };
        for s in
            ["Première partie", "PARTIE II", "Partie 3", "Part One", "Zweiter Teil", "Segunda parte", "Parte prima"]
        {
            assert_eq!(classify_title(s), part(None), "{s}");
        }
        assert_eq!(classify_title("Deuxième partie : L’été"), part(Some("L’été")));
        assert_eq!(classify_title("Part Two — The Storm"), part(Some("The Storm")));
        for s in ["Partie remise", "Part of the plan", "Part two of the plan", "Une partie", "Les parties"] {
            assert_eq!(classify_title(s).kind, ChapterKind::Chapter, "{s}");
        }
    }

    #[test]
    fn parts_above_chapters() {
        let titles =
            |b: &Book| b.chapters.iter().map(|c| (c.kind, c.title.clone().unwrap_or_default())).collect::<Vec<_>>();
        // Parties au niveau 1, chapitres au niveau 2.
        let nested = build_book(
            vec![
                para(RawKind::Heading(1), "Partie 1"),
                para(RawKind::Heading(2), "Départ"),
                para(RawKind::Normal, "Un."),
                para(RawKind::Heading(3), "Intertitre"),
                para(RawKind::Normal, "Deux."),
            ],
            Metadata::default(),
        );
        assert_eq!(
            titles(&nested),
            vec![(ChapterKind::Part, String::new()), (ChapterKind::Chapter, "Départ".to_string())]
        );
        assert!(matches!(nested.chapters[1].blocks[1], Block::Heading { level: 2, .. }));
        // Tout au niveau 1 : le niveau 2 reste celui des intertitres.
        let flat = build_book(
            vec![
                para(RawKind::Heading(1), "Partie 1"),
                para(RawKind::Heading(1), "Départ"),
                para(RawKind::Normal, "Un."),
                para(RawKind::Heading(2), "Intertitre"),
                para(RawKind::Normal, "Deux."),
            ],
            Metadata::default(),
        );
        assert_eq!(flat.chapters.len(), 2);
        assert!(matches!(flat.chapters[1].blocks[1], Block::Heading { level: 2, .. }));
    }

    #[test]
    fn scene_breaks() {
        for s in ["***", "* * *", "#", "~", "⁂", "- - -"] {
            assert!(is_scene_break_text(s), "{s}");
        }
        assert!(!is_scene_break_text("Bonjour"));
        assert!(!is_scene_break_text("ooo"));
    }

    #[test]
    fn whitespace_is_cleaned() {
        let out = clean_inlines(vec![Inline::text("\t Il  était "), Inline::italic("une  fois "), Inline::text(" ")]);
        assert_eq!(out, vec![Inline::text("Il était "), Inline::italic("une fois")]);
    }

    #[test]
    fn finds_a_number_typed_in_the_title() {
        let chapter = |t: &str| strip_repeated_number(ChapterKind::Chapter, 2, t);
        let left = |t: &str| Some(Some(t.to_string()));
        for alone in ["Chapitre 2", "chapitre deux", "CHAPTER II", "Chapitre 5", "2", "2."] {
            assert_eq!(chapter(alone), Some(None), "{alone}");
        }
        for both in ["Chapitre 2 : Le retour", "Chapitre 2 Le retour", "Chapitre deux — Le retour", "2. Le retour"] {
            assert_eq!(chapter(both), left("Le retour"), "{both}");
        }
        for title in
            ["Le retour", "Chapitre un jour", "1984", "20 ans après", "2 frères", "2-3 jours", "2.5", "Chapitres"]
        {
            assert_eq!(chapter(title), None, "{title}");
        }
        let part = |t: &str| strip_repeated_number(ChapterKind::Part, 1, t);
        assert_eq!(part("Première partie"), Some(None));
        assert_eq!(part("Partie 1 : L'été"), left("L'été"));
        assert_eq!(part("L'été"), None);
    }

    #[test]
    fn builds_chapters_from_headings() {
        let book = build_book(
            vec![
                para(RawKind::Title, "Mon roman"),
                para(RawKind::Heading(1), "Prologue"),
                para(RawKind::Normal, "Au début."),
                para(RawKind::Heading(1), "Chapitre 1 : Départ"),
                para(RawKind::Normal, "Un."),
                para(RawKind::Normal, "***"),
                para(RawKind::Normal, "Deux."),
                para(RawKind::Heading(2), "Intertitre"),
                para(RawKind::Normal, "#"),
            ],
            Metadata::default(),
        );
        assert_eq!(book.metadata.title, "Mon roman");
        assert_eq!(book.chapters.len(), 2);
        assert!(!book.chapters[0].numbered);
        assert_eq!(book.chapters[1].title.as_deref(), Some("Départ"));
        assert_eq!(book.chapters[1].blocks.len(), 4); // Un, saut, Deux, intertitre (saut final retiré)
        assert_eq!(book.chapters[1].blocks[1], Block::SceneBreak);
        assert_eq!(book.chapters[1].id, "ch-002");
    }

    #[test]
    fn short_sentences_are_not_chapters() {
        assert!(!looks_like_chapter_title("Un."));
        assert!(!looks_like_chapter_title("Oui."));
        assert!(looks_like_chapter_title("XII"));
        assert!(looks_like_chapter_title("3."));
        assert!(looks_like_chapter_title("Chapitre trois"));
    }

    #[test]
    fn builds_chapters_without_styles() {
        let book = build_book(
            vec![
                para(RawKind::Normal, "Chapitre 1"),
                para(RawKind::Normal, "Il pleuvait."),
                para(RawKind::Normal, "CHAPITRE 2 - La suite"),
                para(RawKind::Normal, "Il pleuvait encore."),
            ],
            Metadata::default(),
        );
        assert_eq!(book.chapters.len(), 2);
        assert_eq!(book.chapters[1].title.as_deref(), Some("La suite"));
    }

    #[test]
    fn single_h1_becomes_book_title() {
        let book = build_book(
            vec![
                para(RawKind::Heading(1), "Le livre"),
                para(RawKind::Heading(2), "Un"),
                para(RawKind::Normal, "Texte."),
            ],
            Metadata::default(),
        );
        assert_eq!(book.metadata.title, "Le livre");
        assert_eq!(book.chapters.len(), 1);
    }
}
