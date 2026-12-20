//! Traduction des messages (interface de l'application et messages du moteur).
//!
//! Les textes sont écrits en français dans le code. Pour chaque autre langue,
//! `i18n/<langue>.json` (à la racine du dépôt, partagé avec l'application)
//! associe à chaque texte français sa traduction. Les paramètres s'écrivent
//! entre accolades : `"Le livre fait {pages} pages"`. Un texte absent du
//! catalogue reste en français.
//!
//! ```
//! use manuce_core::tr;
//! let message = tr!("Le livre fait {pages} pages.", pages = 18);
//! ```

use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

/// Langues de l'interface.
pub const LANGUAGES: &[(&str, &str)] = &[("fr", "Français"), ("en", "English")];

const EN: &str = include_str!("../../../i18n/en.json");

static LANGUAGE: RwLock<String> = RwLock::new(String::new());

fn catalog(lang: &str) -> Option<&'static HashMap<String, String>> {
    static EN_MAP: OnceLock<HashMap<String, String>> = OnceLock::new();
    match lang {
        "en" => Some(EN_MAP.get_or_init(|| serde_json::from_str(EN).unwrap_or_default())),
        _ => None,
    }
}

/// Choisit la langue des messages (`fr`, `en`… ; une région est ignorée).
pub fn set_language(lang: &str) {
    let primary = lang.split(['-', '_']).next().unwrap_or("fr").to_lowercase();
    let known = LANGUAGES.iter().any(|(id, _)| *id == primary);
    if let Ok(mut current) = LANGUAGE.write() {
        *current = if known { primary } else { "en".into() };
    }
}

/// Langue des messages (`fr` par défaut).
pub fn language() -> String {
    LANGUAGE.read().map(|l| if l.is_empty() { "fr".to_string() } else { l.clone() }).unwrap_or_else(|_| "fr".into())
}

/// Le texte dans une langue donnée. Un texte peut porter un contexte, pour
/// distinguer deux sens d'un même mot : `"@undo:Annuler"` s'affiche
/// « Annuler » en français, « Undo » en anglais (et « Annuler » tout court,
/// « Cancel »).
pub fn translate_to(lang: &str, fr: &str) -> String {
    if let Some(t) = catalog(lang).and_then(|c| c.get(fr)) {
        return t.clone();
    }
    match fr.strip_prefix('@').and_then(|rest| rest.split_once(':')) {
        Some((_, text)) => text.to_string(),
        None => fr.to_string(),
    }
}

/// Le texte dans la langue des messages.
pub fn translate(fr: &str) -> String {
    translate_to(&language(), fr)
}

/// Le texte traduit, avec ses paramètres `{nom}` remplacés.
pub fn format(fr: &str, args: &[(&str, String)]) -> String {
    let mut s = translate(fr);
    for (name, value) in args {
        s = s.replace(&format!("{{{name}}}"), value);
    }
    s
}

/// Un nombre décimal à la française (virgule) ou à l'anglaise (point).
pub fn number(x: f32, decimals: usize) -> String {
    let s = format!("{x:.decimals$}");
    if language() == "fr" { s.replace('.', ",") } else { s }
}

/// Traduit un texte écrit en français : `tr!("texte")`, ou avec des
/// paramètres : `tr!("Le livre fait {pages} pages.", pages = n)`.
#[macro_export]
macro_rules! tr {
    ($fr:literal) => {
        $crate::i18n::translate($fr)
    };
    ($fr:literal, $($name:ident = $value:expr),+ $(,)?) => {
        $crate::i18n::format($fr, &[$((stringify!($name), ($value).to_string())),+])
    };
}

/// Marque un texte d'une table de libellés (noms de thèmes, de formats…) :
/// il est rendu tel quel, et traduit à l'affichage avec [`translate`].
#[macro_export]
macro_rules! tr_noop {
    ($fr:literal) => {
        $fr
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogue() {
        assert_eq!(translate_to("fr", "Section vide."), "Section vide.");
        assert_eq!(translate_to("en", "Section vide."), "Empty section.");
        assert_eq!(translate_to("en", "texte inconnu du catalogue"), "texte inconnu du catalogue");
        // Le français reste la langue par défaut (les tests ne changent pas la langue globale).
        assert_eq!(
            format(
                "Le livre fait {pages} pages : Amazon KDP en exige au moins 24 pour un livre broché.",
                &[("pages", "18".into())]
            ),
            "Le livre fait 18 pages : Amazon KDP en exige au moins 24 pour un livre broché."
        );
    }
}
