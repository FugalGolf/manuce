//! Typographie automatique.
//!
//! Transforme le texte « tapé au clavier » en texte composé correctement :
//! guillemets et apostrophes courbes, tirets, points de suspension et, en
//! français, espaces insécables avant `; : ! ?` et à l'intérieur des « ».
//!
//! Le traitement se fait sur toute la suite de fragments d'un paragraphe à la
//! fois, pour gérer correctement un guillemet ou une ponctuation qui tombe à
//! la frontière entre un mot en italique et le texte normal.

use crate::model::{Inline, TypographySettings, normalize_inlines, primary_language};

/// Espace fine insécable (U+202F), utilisée en typographie française.
pub const THIN_NBSP: char = '\u{202F}';
/// Espace insécable ordinaire (U+00A0).
pub const NBSP: char = '\u{00A0}';

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuoteStyle {
    /// “ ” et ‘ ’
    English,
    /// « » avec espaces (fr) ; “ ” pour les citations imbriquées.
    French,
    /// „ “
    German,
    /// « » sans espaces (es, it…)
    Guillemets,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TypoOptions {
    pub smart_quotes: bool,
    pub french_spacing: bool,
    pub quotes: QuoteStyle,
    /// Espace utilisée avant `; ! ? »` et après `«`.
    /// U+202F pour l'impression ; U+00A0 pour les liseuses anciennes qui
    /// n'affichent pas toujours U+202F.
    pub thin_space: char,
}

impl TypoOptions {
    pub fn for_language(language: &str, settings: &TypographySettings, thin_space: char) -> TypoOptions {
        let lang = primary_language(language);
        let quotes = match lang.as_str() {
            "fr" => QuoteStyle::French,
            "de" => QuoteStyle::German,
            "es" | "it" | "pt" | "ca" => QuoteStyle::Guillemets,
            _ => QuoteStyle::English,
        };
        TypoOptions {
            smart_quotes: settings.smart_quotes,
            french_spacing: settings.french_spacing.unwrap_or(lang == "fr"),
            quotes,
            thin_space,
        }
    }

    /// Aucune transformation.
    pub fn none() -> TypoOptions {
        TypoOptions { smart_quotes: false, french_spacing: false, quotes: QuoteStyle::English, thin_space: NBSP }
    }
}

fn is_space(c: char) -> bool {
    matches!(c, ' ' | '\t' | NBSP | THIN_NBSP | '\u{2009}')
}

fn opens_after(prev: Option<char>) -> bool {
    match prev {
        None => true,
        Some(c) => {
            is_space(c) || c == '\n' || matches!(c, '(' | '[' | '{' | '«' | '“' | '‘' | '„' | '—' | '–' | '-' | '/')
        }
    }
}

/// Retire les espaces en fin de sortie (sans toucher aux retours à la ligne).
fn trim_spaces(out: &mut Vec<(char, usize)>) {
    while matches!(out.last(), Some((c, _)) if is_space(*c)) {
        out.pop();
    }
}

/// Applique la typographie à une suite de fragments (un paragraphe).
pub fn apply(inlines: &[Inline], opts: &TypoOptions) -> Vec<Inline> {
    if !opts.smart_quotes && !opts.french_spacing {
        return inlines.to_vec();
    }

    // 1. Aplatir : chaque caractère garde l'indice du fragment d'origine.
    let mut src: Vec<(char, usize)> = Vec::new();
    for (i, inline) in inlines.iter().enumerate() {
        match inline {
            Inline::Text { text, .. } => src.extend(text.chars().map(|c| (c, i))),
            Inline::Break => src.push(('\n', i)),
            // L'appel de note tient une place dans le texte ; la note est traitée à part.
            Inline::Note { .. } => src.push((crate::model::NOTE_MARK, i)),
        }
    }

    // 2. Transformer.
    let mut out: Vec<(char, usize)> = Vec::with_capacity(src.len() + 16);
    // Pile des guillemets doubles ouverts (true = guillemet intérieur).
    let mut quote_stack: Vec<bool> = Vec::new();
    let mut i = 0;
    while i < src.len() {
        let (c, s) = src[i];
        let prev = out.last().map(|x| x.0);
        let next = src.get(i + 1).map(|x| x.0);
        let smart = opts.smart_quotes;
        let fr = opts.french_spacing;

        match c {
            '"' if smart => {
                let opening = opens_after(prev);
                if opening {
                    let inner = !quote_stack.is_empty();
                    quote_stack.push(inner);
                    match (opts.quotes, inner) {
                        (QuoteStyle::French, false) | (QuoteStyle::Guillemets, false) => {
                            out.push(('«', s));
                            if fr {
                                out.push((opts.thin_space, s));
                                // On absorbe les espaces déjà tapées après le guillemet.
                                while matches!(src.get(i + 1), Some((n, _)) if is_space(*n)) {
                                    i += 1;
                                }
                            }
                        }
                        (QuoteStyle::German, false) => out.push(('„', s)),
                        (QuoteStyle::German, true) => out.push(('‚', s)),
                        _ => out.push(('“', s)),
                    }
                } else {
                    let inner = quote_stack.pop().unwrap_or(false);
                    match (opts.quotes, inner) {
                        (QuoteStyle::French, false) | (QuoteStyle::Guillemets, false) => {
                            if fr {
                                trim_spaces(&mut out);
                                if !out.is_empty() {
                                    out.push((opts.thin_space, s));
                                }
                            }
                            out.push(('»', s));
                        }
                        (QuoteStyle::German, false) => out.push(('“', s)),
                        (QuoteStyle::German, true) => out.push(('‘', s)),
                        _ => out.push(('”', s)),
                    }
                }
            }
            '\'' if smart => {
                let opening = opts.quotes == QuoteStyle::English
                    && opens_after(prev)
                    && next.is_some_and(|n| n.is_alphanumeric());
                out.push((if opening { '‘' } else { '’' }, s));
            }
            '.' if smart && next == Some('.') && src.get(i + 2).map(|x| x.0) == Some('.') => {
                out.push(('…', s));
                i += 2;
            }
            '-' if smart && next == Some('-') => {
                out.push(('—', s));
                i += 1;
                if src.get(i + 1).map(|x| x.0) == Some('-') {
                    i += 1;
                }
            }
            '«' if fr => {
                out.push(('«', s));
                while matches!(src.get(i + 1), Some((n, _)) if is_space(*n)) {
                    i += 1;
                }
                out.push((opts.thin_space, s));
            }
            '»' if fr => {
                trim_spaces(&mut out);
                if !out.is_empty() {
                    out.push((opts.thin_space, s));
                }
                out.push(('»', s));
            }
            ';' | '!' | '?' if fr => {
                trim_spaces(&mut out);
                let needs_space = matches!(out.last(), Some((p, _))
                    if *p != '\n' && !matches!(p, '!' | '?' | '(' | '[' | '…'));
                if needs_space {
                    out.push((opts.thin_space, s));
                }
                out.push((c, s));
            }
            ':' if fr => {
                let time = prev.is_some_and(|p| p.is_ascii_digit()) && next.is_some_and(|n| n.is_ascii_digit());
                let url = next == Some('/');
                if time || url {
                    out.push((c, s));
                } else {
                    trim_spaces(&mut out);
                    if matches!(out.last(), Some((p, _)) if *p != '\n') {
                        out.push((NBSP, s));
                    }
                    out.push((c, s));
                }
            }
            _ => out.push((c, s)),
        }
        i += 1;
    }

    // 3. Reconstruire les fragments, chacun avec son style d'origine.
    let mut texts: Vec<String> = vec![String::new(); inlines.len()];
    for (c, s) in out {
        if c != '\n' || !matches!(inlines[s], Inline::Break) {
            texts[s].push(c);
        }
    }
    let rebuilt = inlines
        .iter()
        .zip(texts)
        .map(|(inline, new_text)| match inline {
            Inline::Text { italic, bold, small_caps, lead, link, .. } => Inline::Text {
                text: new_text,
                italic: *italic,
                bold: *bold,
                small_caps: *small_caps,
                lead: *lead,
                link: link.clone(),
            },
            Inline::Break => Inline::Break,
            Inline::Note { inlines } => Inline::Note { inlines: apply(inlines, opts) },
        })
        .collect();
    normalize_inlines(rebuilt)
}

/// Applique la typographie à une chaîne isolée (titre, sous-titre…).
pub fn apply_str(text: &str, opts: &TypoOptions) -> String {
    crate::model::plain_text(&apply(&[Inline::text(text)], opts))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fr() -> TypoOptions {
        TypoOptions::for_language("fr", &TypographySettings::default(), THIN_NBSP)
    }

    fn en() -> TypoOptions {
        TypoOptions::for_language("en", &TypographySettings::default(), THIN_NBSP)
    }

    fn show(s: &str) -> String {
        s.replace(THIN_NBSP, "‹f›").replace(NBSP, "‹i›")
    }

    #[test]
    fn french_quotes_and_spacing() {
        let out = apply_str("\"Bonjour\", dit-il. \"Ça va ?\"", &fr());
        assert_eq!(show(&out), "«‹f›Bonjour‹f›», dit-il. «‹f›Ça va‹f›?‹f›»");
    }

    #[test]
    fn french_punctuation() {
        let out = apply_str("Attention: il pleut! Vraiment ?! Oui; bien sûr...", &fr());
        assert_eq!(show(&out), "Attention‹i›: il pleut‹f›! Vraiment‹f›?! Oui‹f›; bien sûr…");
    }

    #[test]
    fn french_keeps_times_and_urls() {
        assert_eq!(apply_str("À 12:30 sur https://exemple.org", &fr()), "À 12:30 sur https://exemple.org");
    }

    #[test]
    fn french_existing_guillemets_get_thin_spaces() {
        assert_eq!(show(&apply_str("« oui »", &fr())), "«‹f›oui‹f›»");
        assert_eq!(show(&apply_str("«non»", &fr())), "«‹f›non‹f›»");
    }

    #[test]
    fn french_apostrophe_and_dialogue_dash() {
        assert_eq!(apply_str("l'été -- dit-elle", &fr()), "l’été — dit-elle");
    }

    #[test]
    fn french_nested_quotes() {
        let out = apply_str("\"Il a dit \"non\" hier\"", &fr());
        assert_eq!(show(&out), "«‹f›Il a dit “non” hier‹f›»");
    }

    #[test]
    fn english_quotes() {
        let out = apply_str("\"Hello,\" she said. 'Hi.' It's fine--really...", &en());
        assert_eq!(out, "“Hello,” she said. ‘Hi.’ It’s fine—really…");
    }

    #[test]
    fn german_quotes() {
        let de = TypoOptions::for_language("de", &TypographySettings::default(), THIN_NBSP);
        assert_eq!(apply_str("\"Hallo\"", &de), "„Hallo“");
    }

    #[test]
    fn swiss_french_uses_french_rules_by_default() {
        let o = TypoOptions::for_language("fr-CH", &TypographySettings::default(), THIN_NBSP);
        assert!(o.french_spacing);
        let off = TypoOptions::for_language(
            "fr-CH",
            &TypographySettings { smart_quotes: true, french_spacing: Some(false) },
            THIN_NBSP,
        );
        assert_eq!(apply_str("\"Oui ?\"", &off), "«Oui ?»");
    }

    #[test]
    fn works_across_styled_fragments() {
        // « *mot*! » : l'espace fine va dans le fragment du point d'exclamation.
        let out = apply(&[Inline::italic("mot"), Inline::text("!")], &fr());
        assert_eq!(out, vec![Inline::italic("mot"), Inline::text(format!("{THIN_NBSP}!"))]);
        // « *mot* ? » : l'espace ordinaire tapée dans l'italique est remplacée.
        let out = apply(&[Inline::italic("mot "), Inline::text("?")], &fr());
        assert_eq!(out, vec![Inline::italic("mot"), Inline::text(format!("{THIN_NBSP}?"))]);
    }

    #[test]
    fn line_breaks_are_preserved() {
        let out = apply(&[Inline::text("Un !"), Inline::Break, Inline::text("? Deux")], &fr());
        assert_eq!(out, vec![Inline::text(format!("Un{THIN_NBSP}!")), Inline::Break, Inline::text("? Deux")]);
    }

    #[test]
    fn disabled_does_nothing() {
        assert_eq!(apply_str("\"a\" : b", &TypoOptions::none()), "\"a\" : b");
    }
}
