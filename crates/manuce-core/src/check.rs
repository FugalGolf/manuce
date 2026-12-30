//! Contrôle avant publication.
//!
//! Repère ce qui ferait refuser le livre par un revendeur (ISBN faux, titre
//! ou auteur manquant, livre trop court pour l'impression, couverture trop
//! peu définie…) et ce qui gâcherait la lecture (texte provisoire oublié,
//! mot répété, guillemet ou parenthèse non refermés, section vide…).
//!
//! Chaque problème indique où il se trouve (section, bloc, passage) pour que
//! l'application puisse y emmener l'auteur. Certains se corrigent
//! automatiquement : voir [`apply_fix`].

use std::collections::{HashMap, HashSet};

use serde::Serialize;

use crate::cover::{self, MIN_DPI, spine_text_min_pages};
use crate::export::prepare::base_layout;
use crate::export::prepare::section_label;
use crate::images::{file_name, load_image, read_image};
use crate::import::structure::strip_repeated_number;
use crate::import::structure::{clean_inlines, fold};
use crate::model::{Block, Book, ChapterKind, Inline, Link, Picture, Printer, Store, section_numbers};
use crate::tr;

/// En dessous, une image imprimée paraît floue (et Amazon KDP le signale).
const MIN_PICTURE_DPI: f32 = 200.0;

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    /// Le livre risque d'être refusé.
    Error,
    /// À corriger avant de publier.
    Warning,
    /// À vérifier.
    Info,
}

/// Le passage fautif, avec un peu de contexte de part et d'autre.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Excerpt {
    pub before: String,
    pub passage: String,
    pub after: String,
}

impl std::fmt::Display for Excerpt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}[{}]{}", self.before, self.passage, self.after)
    }
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Issue {
    pub severity: Severity,
    pub code: &'static str,
    pub message: String,
    /// Section concernée (indice dans `book.chapters`).
    pub chapter: Option<usize>,
    /// Bloc concerné dans la section.
    pub block: Option<usize>,
    /// Passage dans le bloc : début et longueur en unités UTF-16 (comme l'éditeur).
    pub range: Option<(usize, usize)>,
    pub excerpt: Option<Excerpt>,
    /// Correction automatique possible (voir [`apply_fix`]).
    pub fix: Option<&'static str>,
}

impl Issue {
    fn new(severity: Severity, code: &'static str, message: impl Into<String>) -> Issue {
        Issue {
            severity,
            code,
            message: message.into(),
            chapter: None,
            block: None,
            range: None,
            excerpt: None,
            fix: None,
        }
    }

    fn at(mut self, chapter: usize, block: Option<usize>) -> Issue {
        self.chapter = Some(chapter);
        self.block = block;
        self
    }

    fn passage(mut self, text: &str, start: usize, end: usize) -> Issue {
        let u16 = |byte: usize| text[..byte].encode_utf16().count();
        self.range = Some((u16(start), u16(end) - u16(start)));
        self.excerpt = Some(excerpt(text, start, end));
        self
    }

    fn fix(mut self, fix: &'static str) -> Issue {
        self.fix = Some(fix);
        self
    }
}

/// Le passage et un peu de contexte autour.
fn excerpt(text: &str, start: usize, end: usize) -> Excerpt {
    const CONTEXT: usize = 30;
    let before: Vec<char> = text[..start].chars().collect();
    let after: Vec<char> = text[end..].chars().collect();
    let mut b: String = before[before.len().saturating_sub(CONTEXT)..].iter().collect();
    let mut a: String = after[..after.len().min(CONTEXT)].iter().collect();
    if before.len() > CONTEXT {
        b.insert(0, '…');
    }
    if after.len() > CONTEXT {
        a.push('…');
    }
    Excerpt { before: b.replace('\n', " "), passage: text[start..end].replace('\n', " "), after: a.replace('\n', " ") }
}

// --- ISBN -----------------------------------------------------------------------------

/// Problème d'un ISBN, ou `None` s'il est valide (clé de contrôle comprise).
pub fn isbn_problem(raw: &str) -> Option<String> {
    let raw = raw.trim();
    if raw.chars().any(|c| !(c.is_ascii_digit() || matches!(c, '-' | ' ' | 'X' | 'x'))) {
        return Some(tr!("il ne doit contenir que des chiffres (et des tirets)"));
    }
    let digits: Vec<u32> =
        raw.chars().filter_map(|c| if c == 'X' || c == 'x' { Some(10) } else { c.to_digit(10) }).collect();
    let misplaced_x = digits.iter().rev().skip(1).any(|d| *d == 10);
    match digits.len() {
        13 => {
            if digits.contains(&10) {
                return Some(tr!("un ISBN à 13 chiffres ne contient pas de X"));
            }
            if !(digits[..3] == [9, 7, 8] || digits[..3] == [9, 7, 9]) {
                return Some(tr!("un ISBN à 13 chiffres commence par 978 ou 979"));
            }
            let sum: u32 = digits.iter().enumerate().map(|(i, d)| d * if i % 2 == 0 { 1 } else { 3 }).sum();
            (!sum.is_multiple_of(10))
                .then(|| tr!("la clé de contrôle (dernier chiffre) ne correspond pas : faute de frappe ?"))
        }
        10 => {
            if misplaced_x {
                return Some(tr!("le X n'est permis qu'en dernière position"));
            }
            let sum: u32 = digits.iter().enumerate().map(|(i, d)| d * (10 - i as u32)).sum();
            (!sum.is_multiple_of(11))
                .then(|| tr!("la clé de contrôle (dernier caractère) ne correspond pas : faute de frappe ?"))
        }
        n => Some(tr!("un ISBN compte 10 ou 13 chiffres (celui-ci en a {n})", n = n)),
    }
}

// --- Texte --------------------------------------------------------------------------

/// Les mots d'un texte, avec leur position (en octets).
fn words(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in text.char_indices() {
        let in_word = c.is_alphanumeric() || (start.is_some() && matches!(c, '-' | '\'' | '’'));
        match (in_word, start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                out.push((s, i));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        out.push((s, text.len()));
    }
    out
}

/// Répétitions légitimes (« nous nous sommes », « vous vous », « non non »…).
const ALLOWED_REPEATS: &[&str] = &[
    "nous", "vous", "si", "non", "oui", "tres", "ha", "ah", "oh", "eh", "he", "hi", "bla", "toc", "tic", "tac", "pan",
    "chut", "bon", "bien", "vite", "plus", "had", "that", "no", "yes", "very", "so", "bye", "ho",
];

const PLACEHOLDERS: &[&str] = &["TODO", "XXX", "TK", "FIXME"];
/// Formules de texte provisoire (entre crochets, pour ne pas confondre avec une phrase normale).
const PLACEHOLDER_PHRASES: &[&str] = &[
    "lorem ipsum",
    "[à compléter",
    "[a completer",
    "[à vérifier",
    "[a verifier",
    "[insérer",
    "[inserer",
    "[insert",
    "[todo",
];

fn check_block(issues: &mut Vec<Issue>, chapter: usize, block: usize, text: &str) {
    let ws = words(text);
    // Texte provisoire
    for &(s, e) in &ws {
        if PLACEHOLDERS.contains(&&text[s..e]) {
            issues.push(
                Issue::new(
                    Severity::Error,
                    "placeholder",
                    tr!("Texte provisoire oublié : « {text} »", text = &text[s..e]),
                )
                .at(chapter, Some(block))
                .passage(text, s, e),
            );
        }
    }
    let lower = text.to_lowercase();
    if lower.len() == text.len() {
        for phrase in PLACEHOLDER_PHRASES {
            if let Some(s) = lower.find(phrase) {
                let e = s + phrase.len();
                if text.is_char_boundary(s) && text.is_char_boundary(e) {
                    issues.push(
                        Issue::new(
                            Severity::Error,
                            "placeholder",
                            tr!("Texte provisoire oublié : « {text} »", text = &text[s..e]),
                        )
                        .at(chapter, Some(block))
                        .passage(text, s, e),
                    );
                }
            }
        }
    }
    // Mot répété (« le le »), sans ponctuation entre les deux
    for pair in ws.windows(2) {
        let ((s1, e1), (s2, e2)) = (pair[0], pair[1]);
        let a = fold(&text[s1..e1]);
        if a == fold(&text[s2..e2])
            && text[e1..s2].chars().all(char::is_whitespace)
            && !a.chars().all(|c| c.is_ascii_digit())
            && !ALLOWED_REPEATS.contains(&a.as_str())
        {
            issues.push(
                Issue::new(Severity::Warning, "repeated_word", tr!("Mot répété : « {text} »", text = &text[s1..e2]))
                    .at(chapter, Some(block))
                    .passage(text, s1, e2),
            );
        }
    }
    // Parenthèse ouverte jamais refermée
    let open = text.matches('(').count();
    let close = text.matches(')').count();
    if open > close {
        let s = text.rfind('(').unwrap_or(0);
        issues.push(
            Issue::new(Severity::Warning, "parenthesis", tr!("Parenthèse ouverte mais jamais refermée."))
                .at(chapter, Some(block))
                .passage(text, s, s + 1),
        );
    }
}

/// Une adresse de lien plausible ?
fn valid_url(url: &str) -> bool {
    let url = url.trim();
    let lower = url.to_lowercase();
    let rest = lower.strip_prefix("https://").or_else(|| lower.strip_prefix("http://"));
    match rest {
        Some(host) => host.split(['/', '?', '#']).next().is_some_and(|h| h.contains('.') && !h.contains(' ')),
        None => lower.strip_prefix("mailto:").is_some_and(|m| m.contains('@')),
    }
}

/// Une image du texte : lisible, assez définie pour l'impression, décrite.
fn check_picture(issues: &mut Vec<Issue>, book: &Book, ci: usize, bi: usize, picture: &Picture) {
    let name = file_name(&picture.path);
    match read_image(&picture.path) {
        Err(reason) => issues.push(
            Issue::new(
                Severity::Error,
                "image_unreadable",
                tr!("Image impossible à lire, à remplacer ou à retirer : {reason}", reason = reason),
            )
            .at(ci, Some(bi)),
        ),
        Ok((_, info)) => {
            let layout = base_layout(book);
            let width_mm = layout.width_mm - layout.inner_mm - layout.outer_mm;
            let share = if picture.full_page { 100.0 } else { f32::from(picture.width) };
            let dpi = info.width as f32 / (width_mm * share / 100.0 / 25.4);
            if dpi < MIN_PICTURE_DPI {
                issues.push(
                    Issue::new(
                        Severity::Warning,
                        "image_low_resolution",
                        tr!(
                            "Image « {name} » en {dpi} ppp : elle risque d'être floue une fois imprimée. Réduisez sa largeur ou prenez une version plus grande ({min} ppp au moins, 300 de préférence).",
                            name = name,
                            dpi = dpi.round(),
                            min = MIN_PICTURE_DPI
                        ),
                    )
                    .at(ci, Some(bi)),
                );
            }
        }
    }
    if picture.alt.as_deref().is_none_or(|a| a.trim().is_empty()) {
        issues.push(
            Issue::new(
                Severity::Warning,
                "image_not_described",
                tr!(
                    "Image « {name} » sans description : les lecteurs aveugles ne sauront pas ce qu'elle montre.",
                    name = name
                ),
            )
            .at(ci, Some(bi)),
        );
    }
}

fn check_links(
    issues: &mut Vec<Issue>,
    book: &Book,
    chapter: usize,
    block: usize,
    b: &Block,
    text: &str,
    used: &mut Vec<String>,
) {
    let mut start = 0;
    for inline in b.inlines().unwrap_or_default() {
        let len = match inline {
            Inline::Text { text, .. } => text.len(),
            Inline::Break => 1,
            Inline::Note { .. } => crate::model::NOTE_MARK.len_utf8(),
        };
        if let Inline::Text { link: Some(link), .. } = inline {
            match link {
                Link::Url(url) if !valid_url(url) => issues.push(
                    Issue::new(
                        Severity::Warning,
                        "link_invalid",
                        tr!("Adresse de lien invalide : « {url} »", url = url.trim()),
                    )
                    .at(chapter, Some(block))
                    .passage(text, start, start + len),
                ),
                Link::Url(_) => {}
                Link::Store { store } => {
                    if book.store_links.iter().any(|l| &l.id == store) {
                        if !used.contains(store) {
                            used.push(store.clone());
                        }
                    } else {
                        issues.push(
                            Issue::new(
                                Severity::Warning,
                                "store_link_missing",
                                tr!("Ce lien renvoie à un lien boutique qui n'existe plus."),
                            )
                            .at(chapter, Some(block))
                            .passage(text, start, start + len),
                        );
                    }
                }
            }
        }
        start += len;
    }
}

/// Contrôle le livre. Avec `layout`, compose aussi l'intérieur (nombre de
/// pages, règles d'impression) : c'est plus long.
pub fn check(book: &Book, layout: bool) -> Vec<Issue> {
    let mut issues = Vec::new();
    let m = &book.metadata;

    // Métadonnées
    if m.title.trim().is_empty() {
        issues.push(Issue::new(Severity::Error, "title_missing", tr!("Le titre du livre est vide.")));
    }
    if m.author.trim().is_empty() {
        issues.push(Issue::new(
            Severity::Error,
            "author_missing",
            tr!("Le nom de l'auteur est vide : tous les revendeurs l'exigent."),
        ));
    }
    for (isbn, print) in [(&m.isbn_print, true), (&m.isbn_ebook, false)] {
        if let Some(problem) = isbn.as_deref().filter(|s| !s.trim().is_empty()).and_then(isbn_problem) {
            let end = if problem.ends_with('?') { "" } else { "." };
            let message = if print {
                tr!("ISBN papier invalide : {problem}", problem = problem)
            } else {
                tr!("ISBN numérique invalide : {problem}", problem = problem)
            };
            let code = if print { "isbn_print_invalid" } else { "isbn_ebook_invalid" };
            issues.push(Issue::new(Severity::Error, code, format!("{message}{end}")));
        }
    }
    let digits =
        |s: &Option<String>| s.as_deref().map(|s| s.chars().filter(char::is_ascii_alphanumeric).collect::<String>());
    if let (Some(a), Some(b)) = (digits(&m.isbn_print), digits(&m.isbn_ebook))
        && !a.is_empty()
        && a == b
    {
        issues.push(Issue::new(
            Severity::Warning,
            "isbn_shared",
            tr!("Le même ISBN sert au papier et au numérique : chaque format doit avoir le sien."),
        ));
    }

    if let Some(isbn) = book.large_print.as_ref().map(|e| &e.isbn) {
        if let Some(problem) = isbn.as_deref().filter(|s| !s.trim().is_empty()).and_then(isbn_problem) {
            let end = if problem.ends_with('?') { "" } else { "." };
            let message = tr!("ISBN de l'édition en gros caractères invalide : {problem}", problem = problem);
            issues.push(Issue::new(Severity::Error, "isbn_large_print_invalid", format!("{message}{end}")));
        } else if let Some(own) = digits(isbn).filter(|d| !d.is_empty())
            && [&m.isbn_print, &m.isbn_ebook].into_iter().any(|other| digits(other).as_ref() == Some(&own))
        {
            issues.push(Issue::new(
                Severity::Warning,
                "isbn_shared",
                tr!("L'édition en gros caractères reprend un ISBN du livre : elle doit avoir le sien."),
            ));
        }
    }

    if m.description.as_deref().is_none_or(|d| d.trim().is_empty()) {
        issues.push(Issue::new(
            Severity::Info,
            "description_missing",
            tr!("Pas de description : elle sert de résumé dans l'ebook et de texte de quatrième de couverture."),
        ));
    }

    // Couverture
    match book.cover.front_image.as_deref().filter(|p| !p.is_empty()) {
        None => issues.push(Issue::new(
            Severity::Warning,
            "cover_missing",
            tr!("Pas d'image de couverture : tous les revendeurs en demandent une pour l'ebook."),
        )),
        Some(path) => {
            match load_image(path) {
                Err(e) => {
                    let text = e.to_string();
                    let mut chars = text.chars();
                    let message = chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or(text);
                    issues.push(Issue::new(Severity::Error, "cover_unreadable", message));
                }
                Ok((_, info)) => {
                    let dpi = cover::front_dpi(book, &info);
                    if dpi < MIN_DPI {
                        let (w, h) = cover::front_pixels_needed(book);
                        issues.push(Issue::new(
                        Severity::Warning,
                        "cover_low_resolution",
                        tr!(
                            "Image de couverture en {dpi} ppp : il en faut {min} pour l'impression ({w} × {h} pixels au minimum ; elle en fait {iw} × {ih}).",
                            dpi = dpi.round(),
                            min = MIN_DPI,
                            w = w,
                            h = h,
                            iw = info.width,
                            ih = info.height
                        ),
                    ));
                    }
                    if cover::front_ratio_gap(book, &info) > 0.03 {
                        issues.push(Issue::new(
                        Severity::Info,
                        "cover_ratio",
                        tr!("L'image de couverture n'a pas les proportions du livre : elle sera recadrée sur le papier."),
                    ));
                    }
                }
            }
        }
    }

    // Manuscrit modifié depuis le dernier import
    if crate::reimport::source_status(book).is_some_and(|s| s.changed) {
        issues.push(Issue::new(
            Severity::Info,
            "source_changed",
            tr!("Le manuscrit a été modifié depuis le dernier import : pensez à le réimporter."),
        ));
    }

    // Contenu
    let mut titles: HashSet<String> = HashSet::new();
    let numbers = section_numbers(&book.chapters);
    let mut used_store_links: Vec<String> = Vec::new();
    let mut empty_paragraphs = 0;
    let mut extra_spaces = 0;
    for (ci, ch) in book.chapters.iter().enumerate() {
        let has_text = ch.blocks.iter().any(|b| matches!(b, Block::Image(_)) || !b.plain_text().trim().is_empty());
        // Une page de partie peut ne porter que son titre.
        if !has_text && ch.kind != ChapterKind::Part {
            issues.push(Issue::new(Severity::Warning, "chapter_empty", tr!("Section vide.")).at(ci, None));
        }
        if ch.kind.can_be_numbered()
            && !ch.numbered
            && !ch.is_plate()
            && ch.title.as_deref().is_none_or(|t| t.trim().is_empty())
        {
            issues.push(
                Issue::new(
                    Severity::Info,
                    "chapter_untitled",
                    tr!("Section sans titre ni numéro : elle n'apparaîtra pas dans la table des matières."),
                )
                .at(ci, None),
            );
        }
        if let (Some(n), Some(title)) = (numbers[ci], &ch.title)
            && strip_repeated_number(ch.kind, n, title).is_some()
        {
            let label = section_label(ch.kind, n, &book.metadata.language);
            issues.push(
                Issue::new(
                    Severity::Warning,
                    "title_number",
                    tr!(
                        "Le titre « {title} » répète le numéro : Manuce écrit déjà « {label} » au-dessus.",
                        title = title.trim(),
                        label = label
                    ),
                )
                .at(ci, None)
                .fix("title_numbers"),
            );
        }
        if let Some(t) = ch.title.as_deref().filter(|t| !t.trim().is_empty()) {
            let key = fold(t.trim());
            if !titles.insert(key) {
                issues.push(
                    Issue::new(
                        Severity::Warning,
                        "title_duplicate",
                        tr!("Titre déjà utilisé : « {title} »", title = t.trim()),
                    )
                    .at(ci, None),
                );
            }
        }

        let mut quotes = [0usize; 5]; // « » “ ” "
        for (bi, block) in ch.blocks.iter().enumerate() {
            if let Block::Image(picture) = block {
                check_picture(&mut issues, book, ci, bi, picture);
                continue;
            }
            if block.inlines().is_none() {
                continue;
            }
            let text = block.plain_text();
            if text.trim().is_empty() {
                if matches!(block, Block::Paragraph { .. }) {
                    empty_paragraphs += 1;
                }
                continue;
            }
            if text.contains("  ")
                || text.contains(" \n")
                || text.contains("\n ")
                || text.contains('\t')
                || text.starts_with(' ')
                || text.ends_with(' ')
            {
                extra_spaces += 1;
            }
            for (k, q) in ['«', '»', '“', '”', '"'].iter().enumerate() {
                quotes[k] += text.matches(*q).count();
            }
            check_block(&mut issues, ci, bi, &text);
            check_links(&mut issues, book, ci, bi, block, &text, &mut used_store_links);
        }
        let mut quote_issue = |open: usize, close: usize, pair: &str| {
            if open != close {
                issues.push(
                    Issue::new(
                        Severity::Info,
                        "quotes_unbalanced",
                        tr!(
                            "Guillemets {pair} : {open} ouvrant(s) pour {close} fermant(s) dans cette section. Normal pour une citation sur plusieurs paragraphes ; sinon, un guillemet manque.",
                            pair = pair,
                            open = open,
                            close = close
                        ),
                    )
                    .at(ci, None),
                );
            }
        };
        quote_issue(quotes[0], quotes[1], "« »");
        quote_issue(quotes[2], quotes[3], "“ ”");
        if quotes[4] % 2 == 1 {
            issues.push(
                Issue::new(
                    Severity::Info,
                    "quotes_unbalanced",
                    tr!("Nombre impair de guillemets droits (\") dans cette section : un guillemet manque peut-être."),
                )
                .at(ci, None),
            );
        }
    }
    if empty_paragraphs > 0 {
        issues.push(
            Issue::new(
                Severity::Info,
                "empty_paragraphs",
                if empty_paragraphs == 1 {
                    tr!("Un paragraphe vide : ignoré à l'export, mais autant le retirer.")
                } else {
                    tr!("{n} paragraphes vides : ignorés à l'export, mais autant les retirer.", n = empty_paragraphs)
                },
            )
            .fix("empty_paragraphs"),
        );
    }
    if extra_spaces > 0 {
        issues.push(
            Issue::new(
                Severity::Info,
                "extra_spaces",
                if extra_spaces == 1 {
                    tr!("Un paragraphe avec des espaces en trop (doubles espaces, tabulations, espaces en début ou en fin).")
                } else {
                    tr!(
                        "{n} paragraphes avec des espaces en trop (doubles espaces, tabulations, espaces en début ou en fin).",
                        n = extra_spaces
                    )
                },
            )
            .fix("spaces"),
        );
    }

    // Liens boutique sans adresse pour certaines boutiques
    for id in &used_store_links {
        let Some(link) = book.store_links.iter().find(|l| &l.id == id) else { continue };
        let missing: Vec<String> = Store::ALL
            .iter()
            .filter(|s| link.url_for(Some(**s)).is_none())
            .map(|s| crate::i18n::translate(s.name()))
            .collect();
        if !missing.is_empty() {
            issues.push(Issue::new(
                Severity::Info,
                "store_link_incomplete",
                tr!(
                    "Le lien boutique « {name} » n'a pas d'adresse pour {stores} : il ne sera pas cliquable dans ces EPUB. Donnez-lui une adresse par défaut (votre site, une page universelle) pour les couvrir toutes.",
                    name = link.name,
                    stores = missing.join(", ")
                ),
            ));
        }
    }

    // Impression
    if layout {
        match crate::export::pdf::print_report(book) {
            Ok(report) => {
                let printer = book.cover.printer;
                if printer == Printer::Kdp && report.pages < 24 {
                    issues.push(Issue::new(
                        Severity::Warning,
                        "print_too_short",
                        tr!(
                            "Le livre fait {pages} pages : Amazon KDP en exige au moins 24 pour un livre broché.",
                            pages = report.pages
                        ),
                    ));
                }
                if printer == Printer::Kdp && report.pages > 828 {
                    issues.push(Issue::new(
                        Severity::Error,
                        "print_too_long",
                        tr!(
                            "Le livre fait {pages} pages : c'est plus que le maximum d'Amazon KDP (828).",
                            pages = report.pages
                        ),
                    ));
                }
                if book.cover.spine_text && report.pages < spine_text_min_pages(printer) {
                    issues.push(Issue::new(
                        Severity::Info,
                        "spine_text_omitted",
                        tr!(
                            "{pages} pages : le titre ne sera pas imprimé sur le dos (il faut au moins {min} pages).",
                            pages = report.pages,
                            min = spine_text_min_pages(printer)
                        ),
                    ));
                }
                if let Some(w) = cover::spine_warning(book, &cover::layout(book, report.pages)) {
                    issues.push(Issue::new(Severity::Warning, "cover_spine_estimated", w));
                }
                if let Some(reason) = report.missing_font {
                    issues.push(Issue::new(Severity::Error, "font_missing", tr!("police : {error}", error = reason)));
                }
                for w in report.font_warnings {
                    issues.push(Issue::new(Severity::Warning, "font_warning", w));
                }
                for w in &report.layout_warnings {
                    issues.push(Issue::new(Severity::Info, "layout_warning", w.clone()));
                }
            }
            Err(e) => issues.push(Issue::new(Severity::Error, "layout_failed", e.to_string())),
        }
    }

    issues.sort_by_key(|i| (i.severity, i.chapter.unwrap_or(usize::MAX), i.block.unwrap_or(0)));
    cap(issues)
}

/// Au-delà de [`MAX_PER_CODE`] problèmes du même genre, on résume : une liste
/// de 300 mots répétés n'aide personne.
const MAX_PER_CODE: usize = 25;

fn cap(issues: Vec<Issue>) -> Vec<Issue> {
    let mut seen: HashMap<&'static str, usize> = HashMap::new();
    let mut out = Vec::with_capacity(issues.len());
    let mut hidden: Vec<(Severity, &'static str, usize)> = Vec::new();
    for issue in issues {
        let n = seen.entry(issue.code).or_default();
        *n += 1;
        if *n <= MAX_PER_CODE {
            out.push(issue);
        } else if let Some(h) = hidden.iter_mut().find(|h| h.1 == issue.code) {
            h.2 += 1;
        } else {
            hidden.push((issue.severity, issue.code, 1));
        }
    }
    for (severity, code, n) in hidden {
        let pos = out.iter().rposition(|i| i.code == code).map_or(out.len(), |p| p + 1);
        let message = if n == 1 {
            tr!("… et un autre du même genre.")
        } else {
            tr!("… et {n} autres du même genre.", n = n)
        };
        out.insert(pos, Issue::new(severity, code, message));
    }
    out
}

/// Applique une correction automatique à tout le livre.
pub fn apply_fix(book: &Book, fix: &str) -> Book {
    let mut book = book.clone();
    let numbers = section_numbers(&book.chapters);
    for (ch, number) in book.chapters.iter_mut().zip(numbers) {
        match fix {
            "title_numbers" => {
                if let (Some(n), Some(title)) = (number, &ch.title)
                    && let Some(rest) = strip_repeated_number(ch.kind, n, title)
                {
                    ch.title = rest;
                }
            }
            "empty_paragraphs" => {
                ch.blocks.retain(|b| !matches!(b, Block::Paragraph { .. }) || !b.plain_text().trim().is_empty());
            }
            "spaces" => {
                for block in ch.blocks.iter_mut() {
                    if let Some(inlines) = block.inlines_mut() {
                        *inlines = clean_inlines(std::mem::take(inlines));
                    }
                }
            }
            _ => {}
        }
    }
    book
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Chapter, Metadata};

    fn book(paragraphs: &[&str]) -> Book {
        let mut b = Book::new("Titre", "Autrice");
        b.metadata = Metadata { title: "Titre".into(), author: "Autrice".into(), ..Metadata::default() };
        b.chapters = vec![Chapter {
            id: "ch-001".into(),
            kind: ChapterKind::Chapter,
            title: Some("Un".into()),
            subtitle: None,
            numbered: true,
            blocks: paragraphs.iter().map(|p| Block::paragraph(*p)).collect(),
            origin: None,
        }];
        b
    }

    fn codes(issues: &[Issue]) -> Vec<&'static str> {
        issues.iter().map(|i| i.code).collect()
    }

    #[test]
    fn isbn_validation() {
        assert_eq!(isbn_problem("978-0-306-40615-7"), None);
        assert_eq!(isbn_problem("0-306-40615-2"), None);
        assert_eq!(isbn_problem("080442957X"), None);
        assert!(isbn_problem("978-0-306-40615-8").unwrap().contains("clé"));
        assert!(isbn_problem("978-2-0000-0000-0").unwrap().contains("clé"));
        assert!(isbn_problem("123").unwrap().contains("10 ou 13"));
        assert!(isbn_problem("ISBN 978").is_some());
    }

    #[test]
    fn metadata_problems() {
        let mut b = book(&["Texte."]);
        b.metadata.author.clear();
        b.metadata.isbn_print = Some("978-0-306-40615-8".into());
        let issues = check(&b, false);
        assert!(codes(&issues).contains(&"author_missing"));
        assert!(codes(&issues).contains(&"isbn_print_invalid"));
        assert_eq!(issues[0].severity, Severity::Error);
    }

    #[test]
    fn text_problems_point_to_the_passage() {
        let b = book(&[
            "Il marchait dans le le jardin.",
            "Nous nous sommes vus.",
            "TODO relire ce passage",
            "Une (parenthèse",
        ]);
        let issues = check(&b, false);
        let repeated: Vec<_> = issues.iter().filter(|i| i.code == "repeated_word").collect();
        assert_eq!(repeated.len(), 1, "« nous nous » est permis");
        assert_eq!(repeated[0].block, Some(0));
        assert_eq!(repeated[0].range, Some((17, 5)));
        assert_eq!(repeated[0].excerpt.as_ref().unwrap().passage, "le le");
        assert_eq!(repeated[0].excerpt.as_ref().unwrap().before, "Il marchait dans ");
        let todo = issues.iter().find(|i| i.code == "placeholder").unwrap();
        assert_eq!((todo.severity, todo.block, todo.range), (Severity::Error, Some(2), Some((0, 4))));
        assert!(codes(&issues).contains(&"parenthesis"));
    }

    #[test]
    fn utf16_ranges_with_accents() {
        let b = book(&["Été été"]);
        let issue = check(&b, false).into_iter().find(|i| i.code == "repeated_word").unwrap();
        assert_eq!(issue.range, Some((0, 7)));
    }

    #[test]
    fn structure_problems() {
        let mut b = book(&["Texte."]);
        let mut second = b.chapters[0].clone();
        second.blocks = vec![Block::paragraph("  ")];
        b.chapters.push(second);
        let issues = check(&b, false);
        assert!(codes(&issues).contains(&"chapter_empty"));
        assert!(codes(&issues).contains(&"title_duplicate"));
        assert!(codes(&issues).contains(&"empty_paragraphs"));
    }

    #[test]
    fn a_number_repeated_in_the_title_is_reported_and_fixed() {
        let mut b = book(&["Texte."]);
        b.chapters[0].title = Some("Chapitre 1 : Le départ".into());
        let issue = check(&b, false).into_iter().find(|i| i.code == "title_number").unwrap();
        assert_eq!((issue.chapter, issue.fix), (Some(0), Some("title_numbers")));
        assert_eq!(apply_fix(&b, "title_numbers").chapters[0].title.as_deref(), Some("Le départ"));
        // Sans numéro automatique, l'auteur écrit ce qu'il veut.
        b.chapters[0].numbered = false;
        assert!(!codes(&check(&b, false)).contains(&"title_number"));
        assert_eq!(apply_fix(&b, "title_numbers"), b);
    }

    #[test]
    fn unbalanced_quotes_are_reported_per_section() {
        let b = book(&["« Bonjour, dit-il.", "Personne ne répondit."]);
        assert!(codes(&check(&b, false)).contains(&"quotes_unbalanced"));
        let ok = book(&["« Bonjour », dit-il."]);
        assert!(!codes(&check(&ok, false)).contains(&"quotes_unbalanced"));
    }

    #[test]
    fn long_lists_are_capped() {
        let b = book(&vec!["le le"; 40]);
        let issues = check(&b, false);
        let repeated: Vec<_> = issues.iter().filter(|i| i.code == "repeated_word").collect();
        assert_eq!(repeated.len(), MAX_PER_CODE + 1);
        assert_eq!(repeated.last().unwrap().message, "… et 15 autres du même genre.");
    }

    #[test]
    fn fixes() {
        let mut b = book(&["Il  était   une fois. ", ""]);
        b.chapters[0].blocks.push(Block::paragraph("Fin."));
        let issues = check(&b, false);
        assert!(codes(&issues).contains(&"extra_spaces"));
        let fixed = apply_fix(&apply_fix(&b, "spaces"), "empty_paragraphs");
        assert_eq!(fixed.chapters[0].blocks.len(), 2);
        assert_eq!(fixed.chapters[0].blocks[0].plain_text(), "Il était une fois.");
        let after = check(&fixed, false);
        assert!(!codes(&after).contains(&"extra_spaces") && !codes(&after).contains(&"empty_paragraphs"));
    }
}
