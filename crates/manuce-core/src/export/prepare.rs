//! Préparation commune aux exports EPUB et PDF.
//!
//! On part du livre tel qu'enregistré et on produit une version « prête à
//! composer » : typographie appliquée, chapitres numérotés, libellés
//! traduits, pages de copyright rédigées, marges calculées. Le thème
//! imprimé reçoit exactement cette structure en JSON (voir `docs/FORMAT.md`).

use std::collections::HashMap;

use chrono::Datelike;
use serde::Serialize;
use typst::text::Font;

use crate::Error;
use crate::images::{ImageInfo, read_image};
use crate::large_print::mentions;
use crate::model::{
    Block, Book, ChapterKind, Inline, Link, SceneBreakStyle, Store, primary_language, region, section_numbers,
};
use crate::themes::{self, Theme};
use crate::typography::{self, NBSP, THIN_NBSP, TypoOptions};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Print,
    Ebook,
}

#[derive(Debug, Clone, Serialize)]
pub struct RenderData {
    pub meta: RenderMeta,
    pub labels: Labels,
    pub layout: Layout,
    pub pages: RenderPages,
    /// Sections placées avant la table des matières (dédicace, épigraphe).
    pub lead: Vec<RenderChapter>,
    pub chapters: Vec<RenderChapter>,
    /// Ornement des changements de scène (vide pour un filet ou une ligne blanche).
    pub scene_break: String,
    /// `glyph`, `line` ou `blank`.
    pub scene_break_style: &'static str,
    /// Hauteur des lettrines en lignes (0 : pas de lettrine).
    pub drop_cap_lines: u8,
    /// Police du texte choisie par l'auteur (`None` : celle du thème).
    pub font: Option<String>,
    /// Les caractères de la police personnelle, si c'est elle.
    #[serde(skip)]
    pub own_fonts: Vec<Font>,
    /// Police personnelle qu'on n'a pas pu lire (avec la raison) : celle du thème la remplace.
    #[serde(skip)]
    pub missing_font: Option<String>,
    /// Le livre est divisé en parties.
    pub has_parts: bool,
    /// Images du texte, une fois chacune. Les blocs les désignent par leur nom.
    #[serde(skip)]
    pub images: Vec<RenderImage>,
    /// Images qu'on n'a pas pu lire, laissées de côté (avec la raison).
    #[serde(skip)]
    pub missing_images: Vec<String>,
    /// Toutes les images ont une description.
    #[serde(skip)]
    pub images_described: bool,
    /// Pose dans la page un repère par section et par bloc (aperçu seulement :
    /// voir `pdf::preview`).
    pub trace: bool,
    /// Nombre de blocs de chaque section dans le projet, par identifiant.
    #[serde(skip)]
    pub lengths: HashMap<String, usize>,
}

#[derive(Debug, Clone)]
pub struct RenderImage {
    /// Nom dans l'EPUB et pour Typst : `images/img-001.jpg`.
    pub name: String,
    pub data: Vec<u8>,
    pub info: ImageInfo,
}

impl RenderData {
    /// À l'export, une image manquante arrête tout : un livre ne doit pas
    /// partir à l'impression sans sa carte. (L'aperçu, lui, s'en passe.)
    pub fn require_images(&self) -> Result<(), Error> {
        match self.missing_images.first() {
            None => Ok(()),
            Some(reason) => Err(Error::Picture(reason.clone())),
        }
    }

    /// De même pour la police choisie par l'auteur.
    pub fn require_font(&self) -> Result<(), Error> {
        self.missing_font.clone().map_or(Ok(()), |reason| Err(Error::Font(reason)))
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct RenderMeta {
    pub title: String,
    pub subtitle: Option<String>,
    pub author: String,
    pub publisher: Option<String>,
    /// Langue principale (`fr`).
    pub lang: String,
    /// Région éventuelle (`CH`).
    pub region: Option<String>,
    /// Code complet (`fr-CH`).
    pub language_tag: String,
    pub year: i32,
    pub isbn: Option<String>,
    pub identifier: String,
    pub description: Option<String>,
    /// « Édition en gros caractères », s'il y a lieu.
    pub edition: Option<String>,
    /// Lignes de la page de copyright.
    pub copyright: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Labels {
    pub chapter: String,
    pub contents: String,
    pub rights: String,
    pub published_by: String,
    pub credit: String,
    pub scene_break: String,
    pub start: String,
    pub cover: String,
    /// Résumé d'accessibilité de l'EPUB (lu par les catalogues, pas affiché dans le livre).
    pub accessibility: String,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Layout {
    pub width_mm: f32,
    pub height_mm: f32,
    pub inner_mm: f32,
    pub outer_mm: f32,
    pub top_mm: f32,
    pub bottom_mm: f32,
    pub font_size_pt: f32,
    /// Texte plus espacé, aligné à gauche et sans césure.
    pub large_print: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct RenderPages {
    pub title_page: bool,
    pub copyright_page: bool,
    pub toc: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct RenderChapter {
    pub id: String,
    pub kind: ChapterKind,
    pub title: Option<String>,
    pub subtitle: Option<String>,
    /// « Chapitre 3 », « Première partie », ou rien pour un prologue.
    pub label: Option<String>,
    pub number: Option<u32>,
    /// Apparaît dans la table des matières.
    pub toc: bool,
    /// Premier chapitre du corps du livre (la numérotation des pages repart à 1).
    pub first_body: bool,
    /// Niveau dans la table des matières : 1 sous une partie ou un tome, 2 sous
    /// une partie d'un tome, 0 sinon.
    pub depth: u8,
    /// Le premier paragraphe commence par une lettrine (son premier fragment,
    /// marqué `lead`, commence par une lettre).
    pub drop_cap: bool,
    pub blocks: Vec<Block>,
    /// Indice, dans le chapitre d'origine, de chaque bloc de `blocks` (certains
    /// sont laissés de côté : paragraphes vides, images illisibles).
    #[serde(skip)]
    pub places: Vec<usize>,
}

impl RenderChapter {
    /// Titre à afficher dans une table des matières.
    pub fn toc_title(&self) -> Option<&str> {
        self.title.as_deref().or(self.label.as_deref())
    }

    /// Titre dans la table des matières de l'ebook. Une partie y garde son
    /// numéro (« Première partie : L'été »), qui la distingue d'un chapitre ; un
    /// tome aussi.
    pub fn nav_title(&self, lang: &str) -> Option<String> {
        match (self.kind, &self.label, &self.title) {
            (ChapterKind::Part | ChapterKind::Volume, Some(label), Some(title)) => {
                let sep = if lang == "fr" { "\u{A0}: " } else { ": " };
                Some(format!("{label}{sep}{title}"))
            }
            _ => self.toc_title().map(str::to_string),
        }
    }
}

pub fn labels_for(lang: &str) -> Labels {
    let l =
        |chapter: &str, contents: &str, rights: &str, published_by: &str, credit: &str, scene: &str, start: &str| {
            Labels {
                chapter: chapter.into(),
                contents: contents.into(),
                rights: rights.into(),
                published_by: published_by.into(),
                credit: credit.into(),
                scene_break: scene.into(),
                start: start.into(),
                cover: String::new(),
                accessibility: String::new(),
            }
        };
    let lang = primary_language(lang);
    let cover = match lang.as_str() {
        "en" => "Cover",
        "de" => "Umschlag",
        "es" => "Cubierta",
        "it" => "Copertina",
        _ => "Couverture",
    };
    let labels = match lang.as_str() {
        "en" => l(
            "Chapter",
            "Contents",
            "All rights reserved.",
            "Published by",
            "Typeset with Manuce, free and open-source software.",
            "Scene break",
            "Start",
        ),
        "de" => l(
            "Kapitel",
            "Inhalt",
            "Alle Rechte vorbehalten.",
            "Herausgegeben von",
            "Gesetzt mit Manuce, freier Software.",
            "Szenenwechsel",
            "Beginn",
        ),
        "es" => l(
            "Capítulo",
            "Índice",
            "Todos los derechos reservados.",
            "Publicado por",
            "Maquetado con Manuce, software libre.",
            "Cambio de escena",
            "Inicio",
        ),
        "it" => l(
            "Capitolo",
            "Indice",
            "Tutti i diritti riservati.",
            "Pubblicato da",
            "Impaginato con Manuce, software libero.",
            "Cambio di scena",
            "Inizio",
        ),
        _ => l(
            "Chapitre",
            "Table des matières",
            "Tous droits réservés.",
            "Édité par",
            "Mise en page réalisée avec Manuce, logiciel libre.",
            "Changement de scène",
            "Début",
        ),
    };
    let accessibility = match lang.as_str() {
        "en" => "Entirely textual book, with a table of contents and structured headings.",
        "de" => "Reines Textbuch mit Inhaltsverzeichnis und strukturierten Überschriften.",
        "es" => "Libro íntegramente textual, con índice y títulos estructurados.",
        "it" => "Libro interamente testuale, con indice e titoli strutturati.",
        _ => "Livre entièrement textuel, avec table des matières et titres structurés.",
    };
    Labels { cover: cover.into(), accessibility: accessibility.into(), ..labels }
}

/// Résumé d'accessibilité d'un livre illustré.
fn illustrated_accessibility(lang: &str, described: bool) -> &'static str {
    match (primary_language(lang).as_str(), described) {
        ("en", true) => "Book with a table of contents, structured headings and described images.",
        ("en", false) => {
            "Book with a table of contents and structured headings. Some images do not have a description."
        }
        ("de", true) => "Buch mit Inhaltsverzeichnis, strukturierten Überschriften und beschriebenen Bildern.",
        ("de", false) => {
            "Buch mit Inhaltsverzeichnis und strukturierten Überschriften. Einige Bilder haben keine Beschreibung."
        }
        ("es", true) => "Libro con índice, títulos estructurados e imágenes descritas.",
        ("es", false) => "Libro con índice y títulos estructurados. Algunas imágenes no tienen descripción.",
        ("it", true) => "Libro con indice, titoli strutturati e immagini descritte.",
        ("it", false) => "Libro con indice e titoli strutturati. Alcune immagini non hanno una descrizione.",
        (_, true) => "Livre avec table des matières, titres structurés et images décrites.",
        (_, false) => "Livre avec table des matières et titres structurés. Certaines images n'ont pas de description.",
    }
}

/// Le libellé d'une section numérotée : « Chapitre 3 », « Première partie ».
pub fn section_label(kind: ChapterKind, number: u32, lang: &str) -> String {
    match kind {
        ChapterKind::Part => part_label(number, lang),
        ChapterKind::Volume => volume_label(number, lang),
        _ => format!("{} {number}", labels_for(lang).chapter),
    }
}

/// Le libellé d'un tome dans un coffret : « Tome 2 ».
pub fn volume_label(number: u32, lang: &str) -> String {
    let word = match primary_language(lang).as_str() {
        "en" => "Book",
        "de" => "Band",
        "es" => "Libro",
        "it" => "Volume",
        _ => "Tome",
    };
    format!("{word} {number}")
}

/// Le libellé d'une partie, en toutes lettres jusqu'à douze (« Première
/// partie », « Part One »), en chiffres au-delà. L'import sait relire toutes
/// ces formes (voir `import::structure`).
pub fn part_label(number: u32, lang: &str) -> String {
    let lang = primary_language(lang);
    let lang = if PART_NUMBERS.iter().any(|(l, _)| *l == lang) { lang.as_str() } else { "fr" };
    let words = PART_NUMBERS.iter().find(|(l, _)| *l == lang).map(|(_, w)| w).expect("langue connue");
    match (lang, (number as usize).checked_sub(1).and_then(|i| words.get(i))) {
        ("en", Some(w)) => format!("Part {w}"),
        ("de", Some(w)) => format!("{w} Teil"),
        ("es", Some(w)) => format!("{w} parte"),
        ("it", Some(w)) => format!("Parte {w}"),
        (_, Some(w)) => format!("{w} partie"),
        ("en", None) => format!("Part {number}"),
        ("de", None) => format!("Teil {number}"),
        ("es" | "it", None) => format!("Parte {number}"),
        (_, None) => format!("Partie {number}"),
    }
}

pub(crate) const PART_NUMBERS: &[(&str, [&str; 12])] = &[
    (
        "fr",
        [
            "Première",
            "Deuxième",
            "Troisième",
            "Quatrième",
            "Cinquième",
            "Sixième",
            "Septième",
            "Huitième",
            "Neuvième",
            "Dixième",
            "Onzième",
            "Douzième",
        ],
    ),
    ("en", ["One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine", "Ten", "Eleven", "Twelve"]),
    (
        "de",
        [
            "Erster",
            "Zweiter",
            "Dritter",
            "Vierter",
            "Fünfter",
            "Sechster",
            "Siebter",
            "Achter",
            "Neunter",
            "Zehnter",
            "Elfter",
            "Zwölfter",
        ],
    ),
    (
        "es",
        [
            "Primera",
            "Segunda",
            "Tercera",
            "Cuarta",
            "Quinta",
            "Sexta",
            "Séptima",
            "Octava",
            "Novena",
            "Décima",
            "Undécima",
            "Duodécima",
        ],
    ),
    (
        "it",
        [
            "prima",
            "seconda",
            "terza",
            "quarta",
            "quinta",
            "sesta",
            "settima",
            "ottava",
            "nona",
            "decima",
            "undicesima",
            "dodicesima",
        ],
    ),
];

/// Marges de départ selon la largeur du livre. La marge intérieure (petit
/// fond) est ensuite ajustée au nombre de pages : voir [`kdp_min_inner_mm`].
pub fn base_layout(book: &Book) -> Layout {
    let (w, h) = book.settings.trim.size_mm();
    let (inner, outer, top, bottom) = if w <= 135.0 {
        (18.0, 13.0, 15.0, 17.0)
    } else if w <= 150.0 {
        (19.0, 15.0, 16.0, 18.0)
    } else {
        (21.0, 17.0, 18.0, 20.0)
    };
    Layout {
        width_mm: w,
        height_mm: h,
        inner_mm: inner,
        outer_mm: outer,
        // Lignes plus hautes : l'en-tête garde ses distances.
        top_mm: if book.settings.large_print { top + 4.0 } else { top },
        bottom_mm: bottom,
        font_size_pt: if book.settings.large_print {
            book.settings.font_size_pt
        } else {
            book.settings.font_size_pt.clamp(8.0, 16.0)
        },
        large_print: book.settings.large_print,
    }
}

/// Marge intérieure minimale exigée par Amazon KDP selon le nombre de pages.
pub fn kdp_min_inner_mm(pages: usize) -> f32 {
    let inches = match pages {
        0..=150 => 0.375,
        151..=300 => 0.5,
        301..=500 => 0.625,
        501..=700 => 0.75,
        _ => 0.875,
    };
    inches * 25.4 + 0.5 // une petite marge de sécurité
}

/// Met le premier mot d'un paragraphe à part pour que le thème puisse le
/// composer en petites capitales.
fn add_lead(inlines: &mut Vec<Inline>) {
    let Some(Inline::Text { text, italic, bold, small_caps, lead: false, link }) = inlines.first().cloned() else {
        return;
    };
    if !text.chars().next().is_some_and(char::is_alphabetic) {
        return; // dialogue (« — Bonjour »), guillemet… : pas de lettrine de mot
    }
    let end = text
        .char_indices()
        .find(|(_, c)| !(c.is_alphanumeric() || matches!(c, '’' | '\'' | '-')))
        .map(|(i, _)| i)
        .unwrap_or(text.len());
    let (word, rest) = text.split_at(end);
    let mut replacement =
        vec![Inline::Text { text: word.to_string(), italic, bold, small_caps, lead: true, link: link.clone() }];
    if !rest.is_empty() {
        replacement.push(Inline::Text { text: rest.to_string(), italic, bold, small_caps, lead: false, link });
    }
    inlines.splice(0..1, replacement);
}

fn copyright_lines(book: &Book, target: Target, labels: &Labels, year: i32, typo: &TypoOptions) -> Vec<String> {
    let m = &book.metadata;
    let mut lines = Vec::new();
    if book.settings.large_print {
        lines.push(mentions(&m.language).1.to_string());
    }
    if let Some(notice) = m.copyright_notice.as_deref().filter(|n| !n.trim().is_empty()) {
        lines.extend(notice.lines().map(|l| typography::apply_str(l.trim(), typo)));
    } else {
        if m.author.trim().is_empty() {
            lines.push(format!("© {year}"));
        } else {
            lines.push(format!("© {year} {}", m.author.trim()));
        }
        lines.push(labels.rights.clone());
        let isbn = match target {
            Target::Print => m.isbn_print.as_deref(),
            Target::Ebook => m.isbn_ebook.as_deref(),
        };
        if let Some(isbn) = isbn.filter(|s| !s.trim().is_empty()) {
            lines.push(format!(
                "ISBN{}: {}",
                if primary_language(&m.language) == "fr" { NBSP.to_string() } else { String::new() },
                isbn.trim()
            ));
        }
        if let Some(publisher) = m.publisher.as_deref().filter(|s| !s.trim().is_empty()) {
            lines.push(format!("{} {}", labels.published_by, publisher.trim()));
        }
    }
    if book.settings.pages.credit {
        lines.push(labels.credit.clone());
    }
    lines
}

/// Prépare le livre pour un export.
pub fn prepare(book: &Book, target: Target) -> Result<RenderData, Error> {
    prepare_for(book, target, None)
}

/// Les liens du texte, pour une cible : aucun sur papier ; dans un ebook, les
/// liens boutique prennent l'adresse de la boutique visée (ou l'adresse par
/// défaut), et disparaissent s'il n'y en a pas.
fn resolve_links(inlines: &mut [Inline], book: &Book, target: Target, store: Option<Store>) {
    for inline in inlines {
        if let Inline::Text { link, .. } = inline {
            *link = match (target, link.take()) {
                (Target::Print, _) | (_, None) => None,
                (Target::Ebook, Some(Link::Url(url))) => {
                    Some(url.trim().to_string()).filter(|u| !u.is_empty()).map(Link::Url)
                }
                (Target::Ebook, Some(Link::Store { store: id })) => book
                    .store_links
                    .iter()
                    .find(|l| l.id == id)
                    .and_then(|l| l.url_for(store))
                    .map(|u| Link::Url(u.trim().to_string())),
            };
        }
    }
}

/// Prépare le livre pour une cible et, pour un ebook, une boutique
/// (`None` : EPUB générique).
pub fn prepare_for(book: &Book, target: Target, store: Option<Store>) -> Result<RenderData, Error> {
    let theme: &Theme = themes::get(&book.settings.theme)?;
    let m = &book.metadata;
    let thin = match target {
        Target::Print => THIN_NBSP,
        Target::Ebook => NBSP,
    };
    let typo = TypoOptions::for_language(&m.language, &book.settings.typography, thin);
    let labels = labels_for(&m.language);
    let year = m.year.unwrap_or_else(|| chrono::Local::now().year());
    let opt = |s: &Option<String>| {
        s.as_deref().map(str::trim).filter(|s| !s.is_empty()).map(|s| typography::apply_str(s, &typo))
    };

    let mut images: Vec<RenderImage> = Vec::new();
    // Chemin → nom dans le livre (`None` : illisible).
    let mut image_names: HashMap<String, Option<String>> = HashMap::new();
    let mut missing_images = Vec::new();
    let mut images_described = true;

    let last_volume = book.chapters.iter().rposition(|c| c.kind == ChapterKind::Volume);
    let (mut in_volume, mut in_part) = (false, false);
    let mut rendered: Vec<RenderChapter> = Vec::with_capacity(book.chapters.len());
    for (i, (ch, num)) in book.chapters.iter().zip(section_numbers(&book.chapters)).enumerate() {
        if matches!(ch.kind, ChapterKind::Part | ChapterKind::Volume) || ch.kind.closes_part() {
            in_part = false;
        }
        // Après le dernier tome, les pages sur l'auteur concernent tout le coffret.
        let whole_set = matches!(ch.kind, ChapterKind::AboutAuthor | ChapterKind::AlsoBy) && last_volume < Some(i);
        if ch.kind == ChapterKind::Volume || whole_set {
            in_volume = false;
        }
        // Les paragraphes vides (laissés par l'éditeur) n'ont rien à faire dans le livre.
        let mut blocks: Vec<(usize, Block)> = ch
            .blocks
            .iter()
            .cloned()
            .enumerate()
            .filter(|(_, b)| matches!(b, Block::SceneBreak | Block::Image(_)) || !b.plain_text().trim().is_empty())
            .collect();
        blocks.retain_mut(|(_, block)| {
            let Block::Image(picture) = block else { return true };
            let name = image_names.entry(picture.path.clone()).or_insert_with(|| match read_image(&picture.path) {
                Ok((data, info)) => {
                    let name = format!("images/img-{:03}.{}", images.len() + 1, info.format.extension());
                    images.push(RenderImage { name: name.clone(), data, info });
                    Some(name)
                }
                Err(reason) => {
                    missing_images.push(reason);
                    None
                }
            });
            let Some(name) = name else { return false };
            picture.path.clone_from(name);
            picture.alt = opt(&picture.alt);
            picture.caption = opt(&picture.caption);
            picture.width = picture.width.clamp(10, 100);
            images_described &= picture.alt.is_some();
            true
        });
        // Un changement de scène n'a de sens qu'entre deux passages de texte.
        blocks.dedup_by(|a, b| matches!((&a.1, &b.1), (Block::SceneBreak, Block::SceneBreak)));
        while matches!(blocks.first(), Some((_, Block::SceneBreak))) {
            blocks.remove(0);
        }
        while matches!(blocks.last(), Some((_, Block::SceneBreak))) {
            blocks.pop();
        }
        let (places, mut blocks): (Vec<usize>, Vec<Block>) = blocks.into_iter().unzip();
        for block in blocks.iter_mut() {
            if let Some(inlines) = block.inlines_mut() {
                resolve_links(inlines, book, target, store);
                *inlines = typography::apply(inlines, &typo);
            }
        }
        let mut drop_cap = false;
        if !ch.kind.is_ornamental()
            && !matches!(ch.kind, ChapterKind::Part | ChapterKind::Volume)
            && let Some(Block::Paragraph { inlines, align }) = blocks.iter_mut().find(|b| !matches!(b, Block::Image(_)))
        {
            add_lead(inlines);
            drop_cap = book.settings.drop_cap.lines() > 0
                && *align == crate::model::Align::Justify
                && matches!(inlines.first(), Some(Inline::Text { lead: true, .. }));
        }
        let title = opt(&ch.title);
        let label = num.map(|n| section_label(ch.kind, n, &m.language));
        rendered.push(RenderChapter {
            id: ch.id.clone(),
            kind: ch.kind,
            toc: !ch.kind.is_ornamental() && (title.is_some() || label.is_some()),
            title,
            subtitle: opt(&ch.subtitle),
            label,
            number: num,
            first_body: false,
            depth: u8::from(in_volume) + u8::from(in_part),
            drop_cap,
            blocks,
            places,
        });
        in_part |= ch.kind == ChapterKind::Part;
        in_volume |= ch.kind == ChapterKind::Volume;
    }

    let lead_len = rendered.iter().take_while(|c| c.kind.is_ornamental()).count();
    let chapters = rendered.split_off(lead_len);
    let lead = rendered;
    let mut chapters = chapters;
    // Une carte placée avant le premier chapitre ne prend pas la page 1.
    let is_plate = |c: &RenderChapter| {
        c.title.is_none() && c.label.is_none() && c.blocks.iter().all(|b| matches!(b, Block::Image(_)))
    };
    let first = chapters.iter().position(|c| !is_plate(c)).unwrap_or(0);
    if let Some(first) = chapters.get_mut(first) {
        first.first_body = true;
    }

    let mut labels = labels;
    if !images.is_empty() {
        labels.accessibility = illustrated_accessibility(&m.language, images_described).to_string();
    }

    let pages = &book.settings.pages;
    let mut font = book.settings.font.as_deref().and_then(themes::font).map(|f| f.family.to_string());
    let (mut own_fonts, mut missing_font) = (Vec::new(), None);
    // L'ebook laisse le choix de la police au lecteur.
    if target == Target::Print
        && book.settings.font.as_deref() == Some(themes::CUSTOM_FONT)
        && let Some(custom) = &book.settings.custom_font
    {
        match crate::fonts::load(custom) {
            Ok(fonts) => (own_fonts, font) = (fonts, Some(custom.family.clone())),
            Err(reason) => missing_font = Some(reason),
        }
    }
    Ok(RenderData {
        meta: RenderMeta {
            title: typography::apply_str(m.title.trim(), &typo),
            subtitle: opt(&m.subtitle),
            author: m.author.trim().to_string(),
            publisher: opt(&m.publisher),
            lang: primary_language(&m.language),
            region: region(&m.language),
            language_tag: m.language.clone(),
            year,
            isbn: match target {
                Target::Print => m.isbn_print.clone(),
                Target::Ebook => m.isbn_ebook.clone(),
            }
            .filter(|s| !s.trim().is_empty()),
            identifier: m.identifier.clone(),
            description: opt(&m.description),
            edition: book.settings.large_print.then(|| mentions(&m.language).1.to_string()),
            copyright: copyright_lines(book, target, &labels, year, &typo),
        },
        layout: base_layout(book),
        pages: RenderPages {
            title_page: pages.title_page,
            copyright_page: pages.copyright_page,
            toc: match target {
                Target::Print => pages.toc_print,
                Target::Ebook => pages.toc_ebook,
            },
        },
        labels,
        lead,
        chapters,
        scene_break: match book.settings.scene_break {
            SceneBreakStyle::Theme => theme.scene_break.to_string(),
            other => other.glyphs().unwrap_or_default().to_string(),
        },
        scene_break_style: match book.settings.scene_break {
            SceneBreakStyle::Line => "line",
            SceneBreakStyle::Blank => "blank",
            _ => "glyph",
        },
        drop_cap_lines: book.settings.drop_cap.lines(),
        font,
        own_fonts,
        missing_font,
        has_parts: book.chapters.iter().any(|c| c.kind == ChapterKind::Part),
        images,
        missing_images,
        images_described,
        trace: false,
        lengths: book.chapters.iter().map(|c| (c.id.clone(), c.blocks.len())).collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Chapter, Metadata};

    fn sample() -> Book {
        let mut book = Book::new("Titre", "Autrice");
        book.metadata =
            Metadata { title: "Titre".into(), author: "Autrice".into(), year: Some(2026), ..Metadata::default() };
        let ch = |kind, numbered, title: Option<&str>, text: &str| Chapter {
            id: String::new(),
            kind,
            title: title.map(str::to_string),
            subtitle: None,
            numbered,
            blocks: vec![Block::paragraph(text)],
            origin: None,
        };
        book.chapters = vec![
            ch(ChapterKind::Dedication, false, None, "À ma mère."),
            ch(ChapterKind::Chapter, false, Some("Prologue"), "Il était une fois."),
            ch(ChapterKind::Chapter, true, Some("Départ"), "— Bonjour !"),
            ch(ChapterKind::Chapter, true, None, "L'aube vint."),
            ch(ChapterKind::Acknowledgments, false, Some("Remerciements"), "Merci."),
        ];
        book.renumber_ids();
        book
    }

    #[test]
    fn numbering_and_lead() {
        let data = prepare(&sample(), Target::Print).unwrap();
        assert_eq!(data.lead.len(), 1);
        assert_eq!(data.chapters.len(), 4);
        assert!(data.chapters[0].first_body);
        assert_eq!(data.chapters[0].label, None);
        assert_eq!(data.chapters[1].label.as_deref(), Some("Chapitre 1"));
        assert_eq!(data.chapters[2].label.as_deref(), Some("Chapitre 2"));
        assert_eq!(data.chapters[2].toc_title(), Some("Chapitre 2"));
        // Premier mot isolé : « Il », mais pas de mot isolé après un tiret de dialogue.
        let first = |c: &RenderChapter| c.blocks[0].inlines().unwrap()[0].clone();
        assert!(matches!(first(&data.chapters[0]), Inline::Text { lead: true, ref text, .. } if text == "Il"));
        assert!(matches!(first(&data.chapters[1]), Inline::Text { lead: false, .. }));
        assert!(matches!(first(&data.chapters[2]), Inline::Text { lead: true, ref text, .. } if text == "L’aube"));
        assert_eq!(data.meta.copyright[0], "© 2026 Autrice");
    }

    #[test]
    fn empty_paragraphs_and_stray_scene_breaks_are_dropped() {
        let mut book = sample();
        book.chapters[1].blocks.insert(0, Block::Paragraph { inlines: vec![], align: Default::default() });
        book.chapters[1].blocks.push(Block::paragraph("  "));
        book.chapters[1].blocks.insert(0, Block::SceneBreak);
        book.chapters[1].blocks.push(Block::SceneBreak);
        let data = prepare(&book, Target::Ebook).unwrap();
        assert_eq!(data.chapters[0].blocks.len(), 1);
        assert!(matches!(&data.chapters[0].blocks[0].inlines().unwrap()[0], Inline::Text { lead: true, .. }));
    }

    #[test]
    fn kdp_gutter() {
        assert!(kdp_min_inner_mm(120) < 10.5);
        assert!(kdp_min_inner_mm(320) > 16.0);
    }
}
